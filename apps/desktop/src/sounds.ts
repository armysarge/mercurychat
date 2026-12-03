// The shell's app-sound commands (src-tauri/src/sounds.rs). The shell keeps
// the settings and decides every time whether a sound may play: never on the
// radio's devices, never while transmitting.
import { invoke } from "@tauri-apps/api/core";
import type { ChimeKind } from "./chimes";

export interface SoundPrefs {
  enabled: boolean;
  /** A speaker's name; null is the system default. */
  speaker: string | null;
  volume: number;
  message: boolean;
  delivered: boolean;
  heard: boolean;
  broadcast: boolean;
  file: boolean;
  connected: boolean;
  failed: boolean;
  /** Kept by the shell (Mercury's devices as last seen); never changed here. */
  radioDevices: string[];
}

export interface Speakers {
  speakers: { name: string; radio: boolean }[];
  default: string | null;
  /** Mercury's devices, now or as last seen; empty when never seen. */
  radio: string[];
}

export const loadSoundPrefs = () => invoke<SoundPrefs>("sound_prefs_load");
export const saveSoundPrefs = (prefs: SoundPrefs) => invoke<void>("sound_prefs_save", { prefs });
export const listSpeakers = () => invoke<Speakers>("sound_speakers");
/** `played`, `busy`, or why not (sounds.rs `decide`; SoundSettings words each). */
export const playSound = (kind: ChimeKind, transmitting: boolean, test = false) => invoke<string>("play_sound", { kind, transmitting, test });
