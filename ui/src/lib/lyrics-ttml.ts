import type { Lyrics, LyricWord } from '$lib/api';

const escapeXml = (text: string): string =>
	text
		.replace(/&/g, '&amp;')
		.replace(/</g, '&lt;')
		.replace(/>/g, '&gt;')
		.replace(/"/g, '&quot;');

const clockSecs = (ms: number): string => (Math.max(0, ms) / 1000).toFixed(3);

function spansOf(words: LyricWord[]): string {
	// Providers either mark word breaks with trailing spaces or omit spaces entirely between words.
	const usesTrailingSpace = words.some((w) => /\s$/.test(w.text));
	if (!usesTrailingSpace) {
		return words
			.filter((w) => w.text.trim().length > 0)
			.map((w) => {
				const endMs = Math.max(w.end_ms, w.start_ms);
				return `<span begin="${clockSecs(w.start_ms)}" end="${clockSecs(endMs)}">${escapeXml(w.text.trim())}</span>`;
			})
			.join(' ');
	}

	let out = '';
	for (let i = 0; i < words.length; i++) {
		const w = words[i];
		const endsSpace = /\s$/.test(w.text);
		const clean = w.text.trim();
		if (!clean) continue;
		const endMs = Math.max(w.end_ms, w.start_ms);
		out += `<span begin="${clockSecs(w.start_ms)}" end="${clockSecs(endMs)}">${escapeXml(clean)}</span>`;
		if (endsSpace && i < words.length - 1) out += ' ';
	}
	return out;
}

/** Converts Nocturne's Lyrics payload into Apple TTML for <am-lyrics> without network requests. */
export function lyricsToTtml(lyrics: Lyrics, showRomanized = true): string {
	const sung = lyrics.lines.filter((l) => l.text.trim().length > 0 || (l.words?.length ?? 0) > 0);
	const timed =
		lyrics.synced && sung.some((l) => (l.time_ms ?? 0) > 0 || (l.words?.length ?? 0) > 0);
	const wordTimed = timed && sung.some((l) => (l.words?.length ?? 0) > 0);

	// <am-lyrics> reads transliterations from <head><metadata><iTunesMetadata><transliterations>
	// keyed by itunes:key on <p>, so syllable-level romanization animates along with the lyric.
	const translitEntries: string[] = [];

	const paragraphs = sung.map((line, index) => {
		const key = `L${index}`;
		const agentAttr = line.agent ? ` ttm:agent="${escapeXml(line.agent)}"` : '';
		if (showRomanized && line.romanized) {
			if (line.romanized_words && line.romanized_words.length > 0) {
				translitEntries.push(`<text for="${key}">${spansOf(line.romanized_words)}</text>`);
			} else {
				translitEntries.push(`<text for="${key}">${escapeXml(line.romanized)}</text>`);
			}
		}

		if (!timed) return `<p itunes:key="${key}"${agentAttr}>${escapeXml(line.text)}</p>`;
		const startMs = line.time_ms ?? line.words?.[0]?.start_ms ?? 0;
		const nextStart = sung[index + 1]?.time_ms;

		if (line.words && line.words.length > 0) {
			const lastWordEnd = line.words[line.words.length - 1].end_ms;
			const endMs = Math.max(line.end_time_ms ?? 0, lastWordEnd, startMs);
			return `<p itunes:key="${key}"${agentAttr} begin="${clockSecs(startMs)}" end="${clockSecs(endMs)}">${spansOf(line.words)}</p>`;
		}

		const endMs =
			line.end_time_ms && line.end_time_ms > startMs
				? line.end_time_ms
				: nextStart !== undefined && nextStart > startMs
					? nextStart
					: startMs + 5000;
		return `<p itunes:key="${key}"${agentAttr} begin="${clockSecs(startMs)}" end="${clockSecs(Math.max(endMs, startMs))}">${escapeXml(line.text)}</p>`;
	});

	const translitBlock =
		translitEntries.length > 0
			? `<iTunesMetadata><transliterations><transliteration>${translitEntries.join('')}</transliteration></transliterations></iTunesMetadata>`
			: '';

	const timing = wordTimed ? 'Word' : timed ? 'Line' : 'None';
	return (
		`<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" ` +
		`xmlns:itunes="http://music.apple.com/lyric-ttml-internal" xml:lang="en" ` +
		`itunes:timing="${timing}">` +
		`<head><metadata>${translitBlock}</metadata></head><body><div>${paragraphs.join('')}</div></body></tt>`
	);
}
