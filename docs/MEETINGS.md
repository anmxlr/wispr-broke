# Local meeting notes

In a build with Meetings, open **Settings > Meetings**. The app only records when you press **Start recording**. Get agreement from everyone first. For a trial without recording, import a short mono or stereo PCM WAV. A WAV is treated as one mixed source, so all of its voices get remote speaker labels.

## Summarize an existing transcript

1. Open **Settings > Meetings > Import transcript**. Paste the text or choose **Open text file**. The app accepts UTF-8 TXT, Markdown, VTT and SRT files up to 512 KB. You can edit the text and title before saving.
2. Under **Meeting models**, download **Liquid LFM2 2.6B Transcript Q6_K**. On Windows, also install llama.cpp in **Models > Cleanup**. You can skip the transcriber, speaker model and Python setup for text imports.
3. Choose **Generate notes**. This saves a local copy of the transcript before running the summarizer, even when automatic summaries for recordings are off. If setup is incomplete, choose **Save transcript**, finish setup, then reopen it under **Saved meetings** and choose **Generate notes**.

Include speaker names and timestamps when available. The app keeps the text as supplied, including subtitle cues. It does not infer missing names or times. Use the search box below the notes to check matching lines in the original transcript. Long transcripts produce numbered sections. Deleting a meeting leaves the original file untouched.

## Set up recording or WAV import

1. In **Models**, select an installed transcriber for the language of the call. Meetings uses the same speech engine as dictation.
2. Install [uv](https://docs.astral.sh/uv/getting-started/installation/) if needed and restart the app. Under **Meetings > Meeting models**, choose a speaker model and click its download button. The first installation also sets up an isolated Python 3.12 environment with sherpa-onnx and NumPy. It needs compatible binary packages for your platform.
3. To generate English notes, download **Liquid LFM2 2.6B Transcript Q6_K** in the same section. On Windows, install a llama.cpp engine in **Models > Cleanup**. The normal dictation cleanup weights are unnecessary for meeting notes. Verify **Automatic summary** is enabled, or leave it off to review speakers first.

| Choice | Download | Purpose |
| --- | ---: | --- |
| WeSpeaker ResNet34 LM | 26.5 MB | Default voice embedding model |
| 3D-Speaker CAM++ | 29.6 MB | Alternative voice embedding model |
| Shared pyannote segmentation | 7 MB | Find speaker changes for either option |
| Liquid LFM2 2.6B Transcript Q6_K | 2.11 GB | Optional local summarization |

These are download sizes for weights and exclude the runtime, speech model, and inference memory. Only one speaker option is needed. Try both on the same short recording if labels drift. Language, microphones, background noise, overlapping voices and echo affect the results.

## Record

- Choose your microphone in **Preferences**. Enter your own display name in **Meetings**. The mic is labelled **You** by default.
- On Windows, select the output used for the call. Loopback includes every sound on that output. Use headphones so the microphone does not pick up remote voices.
- On macOS and Linux, route the meeting output to a separate monitor or virtual input and select it under **Meeting audio**. This version requires an input distinct from the microphone and the default input. If none is available, use WAV import.
- Enable **Floating transcript** to show a small always-on-top window on the left. Otherwise follow along in Settings. You can also use **Pop out** and **Hide transcript** during a recording.
- **Mute microphone** silences only your recording track. The meeting app's mute button is independent. **Pause** suspends both tracks and omits that time from the recording. **Stop** ends capture and lets pending analysis finish. Closing Settings while a task is active minimizes it. Keep the app running until processing finishes.

Text updates after roughly 10 to 12 seconds of audio plus processing time. An overloaded device can fall behind. Recording and transcription run independently so the transcript can catch up after you stop. A long meeting can take several minutes or more.

## Review the result

- Open the meeting under **Saved meetings**. Transcript times refer to elapsed recording time. Speaker labels may change when the final pass compares voices across the meeting.
- In **Speakers**, listen to a short sample, enter a name and press **Apply**. In **Transcript**, use the pencil beside an individual remote turn to reassign it or create a new speaker. Local mic turns stay on their own track.
- **Match names from a transcript** accepts labelled text such as `[00:01:06] Alex: I will book the conference room for Monday.` or a single-line WebVTT voice cue. Paste the text, choose **Suggest names**, then review and apply each suggestion. The matcher compares distinctive four-word phrases. It skips ambiguous matches. It does not obtain a roster or read the screen.
- Editing a name or assignment clears old notes. Choose **Generate notes** to use the corrected names. Long transcripts produce separate numbered sections. Use the search under the summary to check who said what. For instance, search for `conference room` to read matching turns with names and timestamps. Verify dates, decisions and action items before relying on the result.
- If analysis fails, use **Retry transcription** on an incomplete meeting with saved audio, or generate the notes again if the transcript is complete. **Remove audio** keeps text and names but removes voice samples. **Delete meeting** removes the saved meeting. Imported source files are left alone.

See [privacy and storage](PRIVACY.md#meetings) and [the implementation](ARCHITECTURE.md#meetings).
