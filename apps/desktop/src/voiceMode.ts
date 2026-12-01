// Rig modes on which the radio transmits its microphone (or a key), not the
// computer's audio: Mercury's tones would not go out (owner, 30 Nov: keyed
// on LSB). Names as Hamlib gives them; anything else, flrig's own data names
// included, is not flagged.
const VOICE = new Set(["USB", "LSB", "AM", "FM", "WFM", "CW", "CWR", "AMS", "DSB", "SAM"]);

export function isVoiceMode(mode: string | null | undefined): boolean {
  return !!mode && VOICE.has(mode.toUpperCase());
}
