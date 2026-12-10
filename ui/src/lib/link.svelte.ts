// Reactive device-link state, driven by the Rust `link-state` event.
import type { LinkState } from './api';

export const link = $state<LinkState>({
	status: 'off',
	error: null,
	server: '',
	selfName: '',
	pairing: null,
	devices: [],
	player: null,
	track: null,
	isPlaying: false,
	remote: false,
	prompt: null,
	matchTheme: false
});

export function applyLinkState(s: LinkState) {
	Object.assign(link, s);
}
