import * as api from './api';
import { listen } from '@tauri-apps/api/event';

const FNV_OFFSET = 0xcbf29ce484222325n;
const FNV_PRIME = 0x100000001b3n;
const U64_MASK = 0xffffffffffffffffn;

function fnv64Hex(input: string): string {
	const bytes = new TextEncoder().encode(input);
	let h = FNV_OFFSET;
	for (const b of bytes) {
		h ^= BigInt(b);
		h = (h * FNV_PRIME) & U64_MASK;
	}
	return h.toString(16).padStart(16, '0');
}

function normName(s: string): string {
	return s.trim().toLowerCase().split(/\s+/).join(' ');
}

export type AiVerdict = 'clean' | 'mark' | 'hide';

const AUTO_SKIP_KEY = 'nocturne_ai_auto_skip';

export const aiFilter = $state({
	hideEnabled: false,
	autoSkip: false,
	loaded: false,
	marked: [] as api.AiArtistEntry[],
	allowed: [] as api.AiArtistEntry[]
});

let channelHide = new Set<string>();
let channelMark = new Set<string>();
let nameHide = new Set<string>();
let nameMark = new Set<string>();
let markedIds = new Set<string>();
let markedNames = new Set<string>();
let allowedIds = new Set<string>();
let allowedNames = new Set<string>();
let version = $state(0);

function applySnapshot(s: api.AiSnapshot) {
	aiFilter.hideEnabled = s.hideEnabled;
	aiFilter.loaded = s.loaded;
	aiFilter.marked = s.marked;
	aiFilter.allowed = s.allowed;
	channelHide = new Set(s.channelHideHashes);
	channelMark = new Set(s.channelMarkHashes);
	nameHide = new Set(s.nameHideHashes);
	nameMark = new Set(s.nameMarkHashes);
	markedIds = new Set(s.marked.map((e) => e.id).filter((x): x is string => Boolean(x)));
	markedNames = new Set(s.marked.map((e) => normName(e.name)));
	allowedIds = new Set(s.allowed.map((e) => e.id).filter((x): x is string => Boolean(x)));
	allowedNames = new Set(s.allowed.map((e) => normName(e.name)));
	version += 1;
}

let started = false;
export function initAiFilter(): () => void {
	if (started) return () => {};
	started = true;
	try {
		aiFilter.autoSkip = localStorage.getItem(AUTO_SKIP_KEY) === '1';
	} catch {}
	api.aiFilterSnapshot().then(applySnapshot).catch(() => {});
	api.aiFilterRefresh(false).then(applySnapshot).catch(() => {});
	let unlisten: (() => void) | null = null;
	listen('ai-filter-changed', () => {
		api.aiFilterSnapshot().then(applySnapshot).catch(() => {});
	})
		.then((fn) => {
			unlisten = fn;
		})
		.catch(() => {});
	return () => {
		unlisten?.();
		started = false;
	};
}

export async function setAiHideEnabled(enabled: boolean): Promise<void> {
	applySnapshot(await api.aiFilterSetHide(enabled));
}

export function setAiAutoSkip(enabled: boolean): void {
	aiFilter.autoSkip = enabled;
	try {
		localStorage.setItem(AUTO_SKIP_KEY, enabled ? '1' : '0');
	} catch {}
}

export async function setAiOverride(
	id: string | null,
	name: string,
	mode: 'ai' | 'human' | 'reset'
): Promise<void> {
	applySnapshot(await api.aiFilterSetOverride(id, name, mode));
}

export function aiOverrideOf(id: string | null | undefined, name: string): 'ai' | 'human' | null {
	void version;
	if (id && allowedIds.has(id)) return 'human';
	if (id && markedIds.has(id)) return 'ai';
	const nn = normName(name);
	if (nn && allowedNames.has(nn)) return 'human';
	if (nn && markedNames.has(nn)) return 'ai';
	return null;
}

export function classifyArtist(id: string | null | undefined, name: string): AiVerdict {
	void version;
	const ov = aiOverrideOf(id, name);
	if (ov === 'human') return 'clean';
	if (ov === 'ai') return 'hide';
	if (id) {
		const h = fnv64Hex(id);
		if (channelHide.has(h)) return 'hide';
		if (channelMark.has(h)) return 'mark';
	}
	const nn = normName(name);
	if (nn) {
		const h = fnv64Hex(nn);
		if (nameHide.has(h)) return 'hide';
		if (nameMark.has(h)) return 'mark';
	}
	return 'clean';
}

export function isSongAi(song: { artists: string; artist_runs?: { id?: string | null; text: string }[] }): AiVerdict {
	void version;
	if (song.artist_runs?.length) {
		let best: AiVerdict = 'clean';
		for (const run of song.artist_runs) {
			const v = classifyArtist(run.id, run.text);
			if (v === 'hide') return 'hide';
			if (v === 'mark') best = 'mark';
		}
		if (best !== 'clean') return best;
	}
	return classifyArtist(null, song.artists);
}
