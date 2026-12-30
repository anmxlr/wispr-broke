"""Offline, non-streaming adapters for the Windows speech worker protocol."""
import json
import os
from pathlib import Path
import struct
import sys


def sravaani(folder, np):
    import onnxruntime as ort
    import sentencepiece
    import torch

    def session(name):
        return ort.InferenceSession(str(folder / name), providers=["CPUExecutionProvider"])

    encoder = session("encoder.onnx")
    decoder = session("decoder_joint.onnx")
    tokenizer = sentencepiece.SentencePieceProcessor(model_file=str(folder / "tokenizer.model"))
    features = torch.load(folder / "preproc.pt", map_location="cpu", weights_only=True)
    p = features["params"]

    def transcribe(samples):
        # NeMo log-mel input. Exclude the padded last frame from normalization.
        n = len(samples) // p["hop_length"]
        if n < 2:
            return ""
        x = torch.tensor(samples)
        x[1:] = x[1:] - p["preemph"] * x[:-1]
        stft = torch.stft(x, p["n_fft"], p["hop_length"], p["win_length"],
                          features["window"].float(), pad_mode="constant", return_complex=True)
        mel = features["fb"].float() @ stft.abs().pow(p["mag_power"])
        logmel = (mel + p["log_zero_guard_value"]).log().reshape(1, 128, -1)
        std, mean = torch.std_mean(logmel[:, :, :n], dim=2, keepdim=True)
        normalized = (logmel - mean) / (std + 1e-5)
        normalized[:, :, n:] = 0
        frames, lengths = encoder.run(None, {"feats": normalized.numpy(), "feature_lengths": np.array([n], np.int64)})
        # The TDT head predicts one of 5001 symbols and a duration of 0 to 4 frames.
        state = np.zeros((1, 1, 640), np.float32)
        inputs = {"tgt": np.array([[5000]], np.int32), "tlen": np.ones(1, np.int32),
                  "h_in": state, "c_in": state}
        tokens = []
        frame = 0
        while frame < int(lengths[0]):
            inputs["f"] = frames[:, :, frame:frame + 1]
            for _ in range(10):
                logits, _, h, c = decoder.run(None, inputs)
                scores = logits.reshape(-1)
                token = int(scores[:-5].argmax())
                if token != 5000:
                    tokens.append(token)
                    inputs.update(tgt=np.array([[token]], np.int32), h_in=h, c_in=c)
                duration = int(scores[-5:].argmax())
                if duration:
                    frame += duration
                    break
            else:
                frame += 1
        return tokenizer.decode(tokens)
    return transcribe


def load(key, folder):
    import numpy as np

    if key in ("akshar", "lite", "whistle-hinglish"):
        from needle import Whistle
        filename = {
            "akshar": "akshar-v4.cact",
            "lite": "akshar-lite-v4.cact",
            "whistle-hinglish": "whistle_hinglish_cq4.cact",
        }[key]
        model = Whistle(str(folder / filename))
        # Romanized Hinglish was trained under Whistle's English language tag.
        language = "en" if key == "whistle-hinglish" else "hi"
        return lambda samples: model.transcribe(samples, language=language)["text"]
    if key == "indic":
        import sherpa_onnx
        model = sherpa_onnx.OfflineRecognizer.from_nemo_ctc(
            model=str(folder / "indicconformer-hi.int8.onnx"),
            tokens=str(folder / "indicconformer-tokens.txt"), num_threads=4)

        def decode(samples):
            stream = model.create_stream()
            stream.accept_waveform(16000, samples)
            model.decode_stream(stream)
            return stream.result.text
        return decode
    if key == "sravaani-live":
        import sherpa_onnx
        model = sherpa_onnx.OnlineRecognizer.from_nemo_ctc(
            model=str(folder / "model-la13.onnx"),
            tokens=str(folder / "tokens.txt"), num_threads=4,
            enable_endpoint_detection=False)

        def decode(samples):
            stream = model.create_stream()
            stream.accept_waveform(16000, samples)
            # The cache-aware export never decodes the trailing partial chunk;
            # pad with silence or the final words are lost.
            stream.accept_waveform(16000, np.zeros(16000 * 13 // 10, np.float32))
            stream.input_finished()
            while model.is_ready(stream):
                model.decode_stream(stream)
            result = model.get_result(stream)
            return result.text if hasattr(result, "text") else result
        return decode
    if key == "sravaani":
        return sravaani(folder, np)

    import torch
    # Avoid oversubscribing the CPU between short dictation chunks.
    torch.set_num_threads(min(4, torch.get_num_threads()))
    if key in ("maya", "srota", "srota-conv", "srota-tutorial", "voxecho"):
        from transformers import AutoProcessor, AutoModelForMultimodalLM
        processor = AutoProcessor.from_pretrained(folder, local_files_only=True)
        model = AutoModelForMultimodalLM.from_pretrained(folder, local_files_only=True).eval()
        # Maya is script-conditioned by prompt. Srota and VoxEcho were trained
        # with the language-agnostic prefix, so no language hint is passed.
        options = {"language": "Hindi", "prompt": "style: mixed"} if key == "maya" else {}

        @torch.inference_mode()
        def qwen_asr(samples):
            inputs = processor.apply_transcription_request(
                audio=samples, **options).to(model.device, model.dtype)
            ids = model.generate(**inputs, max_new_tokens=512, do_sample=False)
            return processor.decode(ids[:, inputs["input_ids"].shape[1]:],
                                    return_format="transcription_only")[0]
        return qwen_asr

    from transformers import WhisperProcessor, WhisperForConditionalGeneration
    processor = WhisperProcessor.from_pretrained(folder, local_files_only=True)
    # Whisper Medium ships half-precision weights. FP16 convolutions are
    # emulated on many Windows CPUs and can exceed the worker timeout.
    model = WhisperForConditionalGeneration.from_pretrained(
        folder, local_files_only=True, dtype=torch.float32).eval()
    # Roman Hinglish Whisper fine-tunes emit Latin text under the English token.
    roman = key in ("hinglish-small-roman", "oriserve-swift", "oriserve-apex",
                    "oriserve-prime", "whisper-base-hinglish", "whisper-tiny-hinglish")
    options = {"language": "en" if roman else "hi", "task": "transcribe"}
    if key == "trelis":
        tok = processor.tokenizer
        prompt = tok.convert_tokens_to_ids(["<|startoftranscript|>", "<|hi|>"])
        prompt += tok("<|mixedcode|>", add_special_tokens=False).input_ids
        prompt += tok.convert_tokens_to_ids(["<|transcribe|>", "<|notimestamps|>"])
        options = {"decoder_input_ids": torch.tensor([prompt])}

    @torch.inference_mode()
    def whisper(samples):
        features = processor.feature_extractor(samples, sampling_rate=16000, return_tensors="pt")
        ids = model.generate(input_features=features.input_features.to(model.device, model.dtype), max_new_tokens=440, **options)
        return processor.tokenizer.decode(ids[0], skip_special_tokens=True)
    return whisper


def serve(key):
    # Native libraries may log to stdout. Keep the protocol pipe separate.
    output = os.fdopen(os.dup(1), "wb")
    os.dup2(2, 1)
    stream = sys.stdin.buffer
    while header := stream.read(4):
        request = json.loads(stream.read(struct.unpack("<I", header)[0]))
        pcm = stream.read(struct.unpack("<I", stream.read(4))[0])
        try:
            if "Hello" in request:
                response = {"Hello": {}}
            elif "Load" in request:
                decode = load(key, Path(request["Load"]["path"]).parent)
                response = {"Loaded": {"capabilities": {
                    "supports_streaming": False,
                    "batch_only": key in ("maya", "zero", "trelis", "hinglish-small-roman",
                                          "oriserve-apex", "oriserve-prime", "srota",
                                          "srota-conv", "srota-tutorial", "voxecho"),
                }}}
            elif "Run" in request:
                import numpy as np
                audio = np.frombuffer(pcm, dtype="<f4")
                limit = 16000 * 30
                text = " ".join(decode(audio[i:i+limit]).strip() for i in range(0, len(audio), limit))
                response = {"Transcript": {"text": text}}
            else:
                response = {"Error": "Unsupported Hindi worker request."}
        except Exception as error:
            response = {"Error": f"Hindi transcription failed ({type(error).__name__}). Check the model installation."}
        data = json.dumps(response).encode()
        output.write(struct.pack("<I", len(data)) + data + bytes(4))
        output.flush()


if __name__ == "__main__":
    if sys.argv[2:3] == ["--check"]:
        load(sys.argv[1], Path(sys.argv[3]))
    else:
        serve(sys.argv[1])
