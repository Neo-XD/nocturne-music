export const WEB_PREF_KEYS = [
	'primary-theme',
	'custom-theme',
	'appearance',
	'zoom',
	'nocturne_locale',
	'nocturne_app_layout',
	'nocturne_fullscreen_layout',
	'nocturne_audio_fx_presets',
	'show_romanized_lyrics',
	'sidebar_collapsed',
	'lt_name'
] as const;

export function readStoredWebPrefs(): Record<string, string> {
	const out: Record<string, string> = {};
	if (typeof localStorage === 'undefined') return out;
	for (const key of WEB_PREF_KEYS) {
		const value = localStorage.getItem(key);
		if (value !== null) out[key] = value;
	}
	return out;
}
