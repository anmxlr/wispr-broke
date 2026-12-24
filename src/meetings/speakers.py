"""Private stdin/stdout worker. No network, audio outside the session, or disk embeddings."""
import hashlib
import json
import sys
import tarfile
from pathlib import Path

import numpy as np
import sherpa_onnx as so

RATE = 16000


def unit(vec):
    return vec / max(1e-8, np.linalg.norm(vec))


class Voices:
    """Match local clusters across windows, with a final pass using all clear turns."""

    def __init__(self):
        self.centres = {}
        self.samples = []

    def match(self, vector, weight, reserved):
        choices = [(float(unit(v) @ vector), k) for k, v in self.centres.items()
                   if k not in reserved]
        score, key = max(choices, default=(-1, 0))
        if score < 0.48:
            key = len(self.centres) + 1
        self.centres[key] = self.centres.get(key, 0) + vector * weight
        self.samples.append((key, vector, weight))
        return key

    def refine(self):
        # Leave ambiguous assignments alone. Compare against a centre without
        # the turn itself so one long turn doesn't dominate its own decision.
        out = []
        for key, vector, weight in self.samples:
            own = self.centres[key] - weight * vector
            other = [(float(unit(v) @ vector), k) for k, v in self.centres.items() if k != key]
            score, candidate = max(other, default=(-1, key))
            if score > 0.67 and score > float(unit(own) @ vector) + 0.18:
                key = candidate
            out.append(key)
        return out


class Diarizer:
    def __init__(self, model, embedding):
        ec = so.SpeakerEmbeddingExtractorConfig(model=str(embedding), num_threads=1)
        self.extractor = so.SpeakerEmbeddingExtractor(ec)
        segment = so.OfflineSpeakerSegmentationModelConfig(
            pyannote=so.OfflineSpeakerSegmentationPyannoteModelConfig(model=str(model)),
            num_threads=1)
        self.engine = so.OfflineSpeakerDiarization(so.OfflineSpeakerDiarizationConfig(
            segmentation=segment, embedding=ec,
            clustering=so.FastClusteringConfig(threshold=0.5),
            min_duration_on=0.2, min_duration_off=0.35))
        self.voices = Voices()

    def turns(self, pcm, mic):
        if len(pcm) < RATE // 5 or np.max(np.abs(pcm)) < 0.002:
            return []
        # Short final windows need padding for the segmentation model.
        data = np.pad(pcm, (0, max(0, 10 * RATE - len(pcm))))
        spans = []
        for part in self.engine.process(data).sort_by_start_time():
            start = max(0, round(part.start * RATE))
            end = min(len(pcm), round(part.end * RATE))
            if end - start >= RATE // 7:
                spans.append([start, end, part.speaker])
        # One transcript per audio interval. Mixed voices cannot be assigned
        # reliably without separate streams. Keep overlaps out of voice profiles.
        edges = sorted({t for a, b, _ in spans for t in (a, b)})
        clean = []
        for a, b in zip(edges, edges[1:]):
            active = {k for x, y, k in spans if x <= a and b <= y}
            if not active:
                continue
            speaker = 0 if mic else (next(iter(active)) if len(active) == 1 else -1)
            if clean and clean[-1][2] == speaker and a - clean[-1][1] < RATE * 0.45:
                clean[-1][1] = b
            else:
                clean.append([a, b, speaker])
        ids = {-1: (-1, None)}
        if mic:
            ids[0] = (0, None)
        else:
            for label in sorted({k for _, _, k in clean if k >= 0}):
                speech = np.concatenate([pcm[a:b] for a, b, k in clean if k == label])
                stream = self.extractor.create_stream()
                stream.accept_waveform(RATE, speech)
                stream.input_finished()
                if len(speech) < RATE * 0.55 or not self.extractor.is_ready(stream):
                    ids[label] = (-2, None)
                    continue
                vector = unit(np.asarray(self.extractor.compute(stream), dtype=np.float32))
                index = len(self.voices.samples)
                key = self.voices.match(vector, min(len(speech) / RATE, 4),
                                        {k for k, _ in ids.values()})
                ids[label] = (key, index)
        return [[a, b, *ids[k]] for a, b, k in clean]


def main():
    folder, embedding = map(Path, sys.argv[1:3])
    model = folder / "segmentation.onnx"
    digest = "220ad67ca923bef2fa91f2390c786097bf305bceb5e261d4af67b38e938e1079"
    if not model.is_file() or hashlib.sha256(model.read_bytes()).hexdigest() != digest:
        with tarfile.open(folder / "segmentation.tar.bz2", "r:bz2") as archive:
            entry = archive.extractfile("sherpa-onnx-pyannote-segmentation-3-0/model.onnx")
            temp = model.with_suffix(".tmp")
            data = entry.read(5992914)
            if hashlib.sha256(data).hexdigest() != digest:
                raise ValueError("Invalid segmentation model")
            temp.write_bytes(data)
            temp.replace(model)
    engine = Diarizer(model, embedding)
    print("true", flush=True)
    for line in sys.stdin.buffer:
        request = json.loads(line)
        if request == "final":
            answer = engine.voices.refine()
        else:
            size, mic = request
            if not 0 < size <= 30 * RATE:
                raise ValueError("Audio window out of range")
            pcm = np.frombuffer(sys.stdin.buffer.read(size * 2), dtype="<i2")
            answer = engine.turns(pcm.astype(np.float32) / 32768, mic)
        print(json.dumps(answer), flush=True)


if __name__ == "__main__":
    main()
