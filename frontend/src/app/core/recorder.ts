/** Sample rate speech models work with. */
export const SPEECH_RATE = 16_000;

/** One recording from the microphone. */
export interface Recording {
  /** Ends it; the recording as a WAV file (16 kHz, mono), base64. */
  stop(): Promise<string>;
  /** Throws it away. */
  cancel(): void;
}

/** 16-bit mono WAV file of the samples. */
export function wav(samples: Float32Array, rate: number): Uint8Array {
  const out = new DataView(new ArrayBuffer(44 + samples.length * 2));
  const word = (at: number, text: string) =>
    [...text].forEach((c, i) => out.setUint8(at + i, c.charCodeAt(0)));
  word(0, 'RIFF');
  out.setUint32(4, 36 + samples.length * 2, true);
  word(8, 'WAVEfmt ');
  out.setUint32(16, 16, true);
  out.setUint16(20, 1, true); // PCM
  out.setUint16(22, 1, true); // mono
  out.setUint32(24, rate, true);
  out.setUint32(28, rate * 2, true);
  out.setUint16(32, 2, true);
  out.setUint16(34, 16, true);
  word(36, 'data');
  out.setUint32(40, samples.length * 2, true);
  samples.forEach((s, i) => {
    const v = Math.max(-1, Math.min(1, s));
    out.setInt16(44 + i * 2, Math.round(v * 32767), true);
  });
  return new Uint8Array(out.buffer);
}

function base64(bytes: Uint8Array): string {
  let text = '';
  for (let i = 0; i < bytes.length; i += 0x8000)
    text += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(text);
}

/** The recorded sound (whatever the window records) as WAV for the speech server. */
export async function toWav(recorded: Blob): Promise<string> {
  // Decoding in a 16 kHz context also converts the sample rate.
  const context = new OfflineAudioContext(1, 1, SPEECH_RATE);
  const sound = await context.decodeAudioData(await recorded.arrayBuffer());
  const mono = new Float32Array(sound.length);
  for (let c = 0; c < sound.numberOfChannels; c++) {
    sound.getChannelData(c).forEach((v, i) => (mono[i] += v / sound.numberOfChannels));
  }
  return base64(wav(mono, SPEECH_RATE));
}

/** Starts recording (the first time Windows asks for access to the microphone). */
export async function record(): Promise<Recording> {
  const stream = await navigator.mediaDevices.getUserMedia({
    audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true },
  });
  const recorder = new MediaRecorder(stream);
  const pieces: Blob[] = [];
  recorder.ondataavailable = (e) => pieces.push(e.data);
  const release = () => stream.getTracks().forEach((track) => track.stop());
  recorder.start();
  return {
    stop: () =>
      new Promise((done, fail) => {
        recorder.onstop = () => {
          release();
          toWav(new Blob(pieces, { type: recorder.mimeType })).then(done, fail);
        };
        recorder.stop();
      }),
    cancel: () => {
      recorder.onstop = null;
      recorder.stop();
      release();
    },
  };
}
