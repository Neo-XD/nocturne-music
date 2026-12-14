// Shared singleton for WASAPI beat-reactive visualizer energy; ref-counted so loopback only runs when visible.
import * as api from './api';
import type { UnlistenFn } from '@tauri-apps/api/event';

export const beatState = {
	bass: 0,
	beat: 0,
	energy: 0,
	lastAt: 0
};

let refCount = 0;
let unlisten: UnlistenFn | null = null;
let listening = false;

function syncBackend() {
	const want = refCount > 0;
	api.setVisualizerActive(want).catch(() => {});
	if (want && !listening) {
		listening = true;
		api.onAudioBeat((frame) => {
			beatState.bass = frame.bass;
			beatState.beat = frame.beat;
			beatState.energy = frame.energy;
			beatState.lastAt = performance.now();
		})
			.then((fn) => {
				if (refCount > 0) {
					unlisten = fn;
				} else {
					fn();
					listening = false;
				}
			})
			.catch(() => {
				listening = false;
			});
	} else if (!want) {
		beatState.bass = 0;
		beatState.beat = 0;
		beatState.energy = 0;
		if (unlisten) {
			unlisten();
			unlisten = null;
		}
		listening = false;
	}
}

export function retainVisualizer(): () => void {
	refCount += 1;
	if (refCount === 1) syncBackend();
	let released = false;
	return () => {
		if (released) return;
		released = true;
		refCount = Math.max(0, refCount - 1);
		if (refCount === 0) syncBackend();
	};
}
