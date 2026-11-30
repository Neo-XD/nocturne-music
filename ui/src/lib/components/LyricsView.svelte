<script lang="ts">
	import * as api from '$lib/api';
	import {
		playback,
		lyricsSync,
		prefs,
		type LyricsAnimationStyle
	} from '$lib/player.svelte';
	import LyricsSyncDock from '$lib/components/LyricsSyncDock.svelte';
	import { openLyricSelector } from '$lib/lyric-selector.svelte';
	import {
		appleV2GraphemeProgress,
		buildAppleV2LineTiming
	} from '$lib/lyrics-animation';

	// `expanded` only sizes the type and centres the column. The owner of the extra room (the side
	// panel, or the now-playing view) decides how much there is. Toggling it must not remount this
	// component, or the lyrics refetch and the scroll position is lost.
	// `compact` is the mini-player: a ~220px column with no room for the source footer or a
	// scrollbar. It only shrinks the type and chrome; the sync/auto-scroll logic is identical.
	let {
		expanded = false,
		compact = false
	}: {
		expanded?: boolean;
		compact?: boolean;
	} = $props();

	/** "3:21" / "1:02:03" → seconds. */
	function durationSecs(d?: string): number | undefined {
		if (!d) return undefined;
		const parts = d.split(':').map(Number);
		if (!parts.length || parts.some(Number.isNaN)) return undefined;
		return parts.reduce((a, b) => a * 60 + b, 0);
	}

	let lyrics = $state<api.Lyrics | null>(null);
	let loading = $state(true);
	let scroller: HTMLElement | undefined = $state();

	$effect(() => {
		const unlisten = api.onLyricsUpdated((payload) => {
			if (payload.video_id !== playback.now?.videoId) return;
			lyrics = payload.lyrics;
		});
		return () => {
			unlisten.then((u) => u());
		};
	});

	function openSelector() {
		const now = playback.now;
		if (!now) return;
		const queueItem = playback.queue.items[playback.queue.currentIndex];
		const album = queueItem?.video_id === now.videoId ? queueItem.album : undefined;
		openLyricSelector({
			videoId: now.videoId,
			initialTitle: now.title,
			initialArtist: now.artists,
			album,
			duration: durationSecs(now.duration)
		});
	}

	// videoId of the fetch whose result is (or will be) shown — guards stale responses.
	let requested = '';
	let currentTrackId = '';

	$effect(() => {
		const vid = playback.now?.videoId;
		if (vid && vid !== currentTrackId) {
			currentTrackId = vid;
			hasScrolled = false;
			userScrollUntil = 0;
			if (scroller) {
				scroller.scrollTo({ top: 0, behavior: 'instant' });
			}
		}
	});

	$effect(() => {
		const now = playback.now;
		if (!now) {
			requested = '';
			lyrics = null;
			loading = false;
			return;
		}
		if (now.videoId === requested) return;
		const id = (requested = now.videoId);
		loading = true;
		lyrics = null;
		hasScrolled = false;
		userScrollUntil = 0;
		if (scroller) {
			scroller.scrollTo({ top: 0, behavior: 'instant' });
		}
		// Album isn't in now-playing, but the queue item usually has it — better LRCLIB matching.
		const album = playback.queue.items[playback.queue.currentIndex]?.album;
		api.getLyrics({
			videoId: id,
			title: now.title,
			artists: now.artists,
			album: album ?? undefined,
			duration: durationSecs(now.duration)
		})
			.then((l) => {
				if (requested !== id) return;
				lyrics = l;
				loading = false;
				hasScrolled = false;
				userScrollUntil = 0;
				if (scroller) {
					scroller.scrollTo({ top: 0, behavior: 'instant' });
				}
			})
			.catch(() => {
				if (requested !== id) return;
				loading = false;
			});
	});

	// mpv's position arrives ~4x a second. Run a local clock forward from each one so the karaoke
	// sweep moves every frame instead of stepping four times a second.
	let interpolatedPosSecs = $state(playback.position);
	const currentAnimStyle = $derived(prefs.lyricsAnimationStyle || 'wave');

	const needsFrameClock = $derived(
		!!lyrics?.synced &&
		(currentAnimStyle === 'spicy' ||
			currentAnimStyle === 'apple_v2' ||
			lyrics.lines.some((l) => (l.words?.length ?? 0) > 0))
	);

	$effect(() => {
		const pos = playback.position;
		if (playback.paused || !needsFrameClock) {
			interpolatedPosSecs = pos;
			return;
		}
		const base = pos;
		const baseAt = performance.now();
		interpolatedPosSecs = pos;
		let frameId = requestAnimationFrame(function tick() {
			interpolatedPosSecs = base + (performance.now() - baseAt) / 1000;
			frameId = requestAnimationFrame(tick);
		});
		return () => cancelAnimationFrame(frameId);
	});

	// Offset adjusted position in ms (BetterLyrics style offset sync)
	const posMs = $derived(interpolatedPosSecs * 1000 + lyricsSync.currentOffsetMs);

	// Compute start and end times for every line for timing-accurate state and simultaneous lyrics
	const lineTimings = $derived.by(() => {
		const lines = lyrics?.lines;
		if (!lines) return [];
		return lines.map((line, j) => {
			const startMs = line.time_ms ?? 0;
			let endMs = line.end_time_ms;
			if (!endMs || endMs <= startMs) {
				if (line.words && line.words.length > 0) {
					const lastWord = line.words[line.words.length - 1];
					if (lastWord.end_ms && lastWord.end_ms > startMs) {
						endMs = lastWord.end_ms;
					}
				}
			}
			if (!endMs || endMs <= startMs) {
				const next = lines[j + 1];
				if (next?.time_ms !== undefined && next.time_ms > startMs) {
					endMs = next.time_ms;
				} else {
					endMs = startMs + 4000;
				}
			}
			return { startMs, endMs };
		});
	});

	// Apple V2 timing is presentation-only and depends only on the loaded lyrics. It is derived
	// once when lyrics/style change; animation frames only read the precomputed grapheme ranges.
	const appleV2LineTimings = $derived.by(() => {
		const loadedLyrics = lyrics;
		if (currentAnimStyle !== 'apple_v2' || !loadedLyrics?.synced) return [];
		return loadedLyrics.lines.map((_, index) =>
			buildAppleV2LineTiming(loadedLyrics.lines, index, true)
		);
	});

	// Linger duration based on chosen animation style
	const lingerMs = $derived.by(() => {
		const s = currentAnimStyle;
		if (s === 'spicy') return 140;
		if (s === 'wave') return 180;
		if (s === 'apple' || s === 'apple_v2') return 120;
		if (s === 'glow') return 200;
		if (s === 'fade') return 180;
		if (s === 'slide') return 140;
		return 0; // og, karaoke, none
	});

	// Active singing lines (supports simultaneous lyrics!)
	const activeIndices = $derived.by(() => {
		if (!lyrics?.synced || !lineTimings.length) return [];
		const currentMs = posMs;
		const result: number[] = [];

		for (let j = 0; j < lineTimings.length; j++) {
			const { startMs, endMs } = lineTimings[j];
			if (currentMs >= startMs && currentMs < endMs) {
				result.push(j);
			}
		}

		// If pos is in between lines, find last line that started
		if (result.length === 0) {
			let last = -1;
			for (let j = 0; j < lineTimings.length; j++) {
				if (lineTimings[j].startMs <= currentMs) {
					last = j;
				} else {
					break;
				}
			}
			if (last >= 0 && currentMs < lineTimings[last].endMs + lingerMs) {
				result.push(last);
			}
		}

		return result;
	});

	// Lingering lines (completed within lingerMs)
	const lingeredIndices = $derived.by(() => {
		if (!lyrics?.synced || lingerMs <= 0 || !lineTimings.length) return [];
		const currentMs = posMs;
		const result: number[] = [];
		for (let j = 0; j < lineTimings.length; j++) {
			const { endMs } = lineTimings[j];
			if (currentMs >= endMs && currentMs < endMs + lingerMs) {
				result.push(j);
			}
		}
		return result;
	});

	// Auto-scroll target: Only scroll to next lyric when the previous line is actually done!
	const scrollTargetIndex = $derived.by(() => {
		if (!lyrics?.synced || !lineTimings.length) return -1;
		const currentMs = posMs;

		if (activeIndices.length > 0) {
			// If active line(s) exist, find the first active line that is NOT yet done.
			// As long as the line is singing, keep focus on it!
			const firstNotDone = activeIndices.find((idx) => currentMs < lineTimings[idx].endMs);
			if (firstNotDone !== undefined) {
				return firstNotDone;
			}
			return activeIndices[activeIndices.length - 1];
		}

		// Gap between cues: stay on last finished line until next line is starting
		let lastDone = -1;
		for (let j = 0; j < lineTimings.length; j++) {
			if (currentMs >= lineTimings[j].endMs) {
				lastDone = j;
			} else {
				break;
			}
		}
		if (lastDone + 1 < lineTimings.length) {
			if (currentMs >= lineTimings[lastDone + 1].startMs - 350) {
				return lastDone + 1;
			}
		}
		return lastDone;
	});

	// Auto-scroll pauses while the user is scrolling (wheel/touch/scrollbar), resumes after 3s.
	let userScrollUntil = 0;
	let hasScrolled = false;
	let springRaf = 0;
	let springPos = 0;
	let springTarget = 0;
	let springVelocity = 0;

	function stopSpringScroll() {
		if (springRaf) {
			cancelAnimationFrame(springRaf);
			springRaf = 0;
		}
		springVelocity = 0;
	}

	function springScrollTo(el: HTMLElement, target: number) {
		const maxScroll = Math.max(0, el.scrollHeight - el.clientHeight);
		springTarget = Math.max(0, Math.min(target, maxScroll));
		if (!springRaf) {
			springPos = el.scrollTop;
			let lastTime = performance.now();
			const step = (now: number) => {
				if (!scroller || Date.now() < userScrollUntil) {
					stopSpringScroll();
					return;
				}
				const dt = Math.min((now - lastTime) / 1000, 0.05);
				lastTime = now;
				const displacement = springTarget - springPos;
				const accel = displacement * 180 - springVelocity * 26;
				springVelocity += accel * dt;
				springPos += springVelocity * dt;
				if (Math.abs(displacement) < 0.5 && Math.abs(springVelocity) < 5) {
					scroller.scrollTop = springTarget;
					stopSpringScroll();
					return;
				}
				scroller.scrollTop = springPos;
				springRaf = requestAnimationFrame(step);
			};
			springRaf = requestAnimationFrame(step);
		}
	}

	function onUserScroll() {
		stopSpringScroll();
		userScrollUntil = Date.now() + 3000;
	}

	$effect(() => () => stopSpringScroll());

	let wasExpanded: boolean | undefined;

	$effect(() => {
		const i = scrollTargetIndex;
		if (expanded !== wasExpanded) {
			wasExpanded = expanded;
			hasScrolled = false;
			userScrollUntil = 0;
		}
		if (!scroller) return;
		if (i < 0) {
			if (!hasScrolled) {
				// Lyrics loaded but no active cue yet (lead-in silence) — scroll to first line
				// so the user can read ahead rather than staring at a blank top.
				const firstLine = lyrics?.lines?.length ? scroller.querySelector('[data-line="0"]') : null;
				if (firstLine) {
					const lineRect = firstLine.getBoundingClientRect();
					const boxRect = scroller.getBoundingClientRect();
					scroller.scrollTo({
						top: scroller.scrollTop + (lineRect.top - boxRect.top) - (boxRect.height - lineRect.height) / 2,
						behavior: 'instant'
					});
				} else {
					scroller.scrollTo({ top: 0, behavior: 'instant' });
				}
			}
			return;
		}
		if (Date.now() < userScrollUntil) return;
		const line = scroller.querySelector(`[data-line="${i}"]`);
		if (!line) return;
		const lineRect = line.getBoundingClientRect();
		const boxRect = scroller.getBoundingClientRect();
		const targetTop =
			i === 0 && !expanded
				? 0
				: scroller.scrollTop + (lineRect.top - boxRect.top) - (boxRect.height - lineRect.height) / 2;
		if (hasScrolled && currentAnimStyle === 'spicy') {
			springScrollTo(scroller, targetTop);
		} else {
			stopSpringScroll();
			scroller.scrollTo({
				top: targetTop,
				behavior: hasScrolled ? 'smooth' : 'instant'
			});
		}
		hasScrolled = true;
	});

	// Autoscroll for unsynced (plain) lyrics based on playback progress
	const durationNum = $derived(playback.duration || durationSecs(playback.now?.duration) || 0);
	const unsyncedProgress = $derived(
		durationNum > 6 ? Math.min(Math.max((playback.position - 2) / (durationNum - 4), 0), 1) : 0
	);

	$effect(() => {
		if (lyrics?.synced || !lyrics || !scroller || loading || Date.now() < userScrollUntil) return;
		const progress = unsyncedProgress;
		const maxScroll = scroller.scrollHeight - scroller.clientHeight;
		if (maxScroll > 0) {
			scroller.scrollTo({
				top: progress * maxScroll,
				behavior: 'smooth'
			});
		}
	});

	function seekTo(line: api.LyricLine) {
		if (line.time_ms === undefined) return;
		const secs = line.time_ms / 1000;
		playback.position = secs;
		userScrollUntil = 0;
		api.seek(secs);
	}

	function getWordProgress(word: api.LyricWord, currentMs: number): number {
		if (currentMs <= word.start_ms) return 0;
		if (currentMs >= word.end_ms) return 1;
		const dur = word.end_ms - word.start_ms;
		if (dur <= 0) return 1;
		return (currentMs - word.start_ms) / dur;
	}

	// 5th-order smootherstep for buttery smooth interpolation without abrupt starts or stops
	function easeSwipe(t: number): number {
		const c = Math.max(0, Math.min(1, t));
		return c * c * c * (c * (c * 6 - 15) + 10);
	}

	function getAppleV2GraphemeBackground(progress: number): string {
		if (progress <= 0) {
			return 'linear-gradient(90deg, color-mix(in srgb, var(--foreground) 35%, transparent) 0%, color-mix(in srgb, var(--foreground) 35%, transparent) 100%)';
		}
		if (progress >= 1) {
			return 'linear-gradient(90deg, var(--foreground) 0%, var(--foreground) 100%)';
		}
		const smooth = easeSwipe(progress);
		const pct = Math.min(100, Math.max(0, Math.round(smooth * 100)));
		const tail = Math.min(100, pct + 4);
		return `linear-gradient(90deg, var(--foreground) 0%, var(--foreground) ${pct}%, color-mix(in srgb, var(--foreground) 35%, transparent) ${tail}%, color-mix(in srgb, var(--foreground) 35%, transparent) 100%)`;
	}

	function getWordRenderInfo(word: api.LyricWord, currentMs: number, style: LyricsAnimationStyle) {
		const rawProgress = getWordProgress(word, currentMs);
		const isCurrent = rawProgress > 0 && rawProgress < 1;
		const isFinished = rawProgress >= 1;
		const progress = easeSwipe(rawProgress);
		const pct = Math.min(100, Math.max(0, Math.round(progress * 100)));
		const tail = Math.min(100, pct + 4);

		if (style === 'spicy') {
			const dim = 'color-mix(in srgb, var(--foreground) 34%, transparent)';
			if (rawProgress <= 0) {
				return {
					bg: `linear-gradient(90deg, ${dim} 0%, ${dim} 100%)`,
					cls: '',
					style: 'transform: translate3d(0, 0px, 0) scale(1); will-change: transform;'
				};
			}
			if (isFinished) {
				return {
					bg: 'linear-gradient(90deg, var(--foreground) 0%, var(--foreground) 100%)',
					cls: '',
					style: 'transform: translate3d(0, -2.20px, 0) scale(1); filter: drop-shadow(0 0 4.0px rgba(255,255,255,0.18)); will-change: transform;'
				};
			}
			const lead = Math.max(0, pct - 4);
			const feather = Math.min(100, pct + 10);
			// C1-continuous lift: 0px at t=0 -> smooth peak -> -2.20px at t=1 (zero snap at either end).
			const rise = 1 - Math.pow(1 - progress, 3);
			const pulse = Math.sin(progress * Math.PI);
			const liftPx = -(rise * 2.2 + pulse * 0.8);
			const scale = 1 + pulse * 0.032;
			const glowPx = (4 + pulse * 10).toFixed(1);
			const glowAlpha = (0.18 + pulse * 0.48).toFixed(2);
			return {
				bg: `linear-gradient(90deg, var(--foreground) 0%, var(--foreground) ${lead}%, ${dim} ${feather}%, ${dim} 100%)`,
				cls: '',
				style: `transform: translate3d(0, ${liftPx.toFixed(2)}px, 0) scale(${scale.toFixed(4)}); filter: drop-shadow(0 0 ${glowPx}px rgba(255,255,255,${glowAlpha})); will-change: transform;`
			};
		}
		if (style === 'wave') {
			return {
				bg: `linear-gradient(90deg, var(--foreground) 0%, var(--foreground) ${pct}%, color-mix(in srgb, var(--foreground) 75%, transparent) ${Math.min(100, pct + 2)}%, var(--muted-foreground) ${tail}%, var(--muted-foreground) 100%)`,
				cls: isCurrent ? 'scale-[1.025] drop-shadow-[0_0_12px_rgba(255,255,255,0.4)]' : '',
				style: ''
			};
		}
		if (style === 'apple') {
			return {
				bg: `linear-gradient(90deg, var(--foreground) 0%, var(--foreground) ${pct}%, color-mix(in srgb, var(--foreground) 38%, transparent) ${tail}%, color-mix(in srgb, var(--foreground) 38%, transparent) 100%)`,
				cls: isCurrent ? 'scale-[1.02] drop-shadow-[0_0_12px_rgba(255,255,255,0.5)]' : '',
				style: ''
			};
		}
		if (style === 'karaoke') {
			return {
				bg: `linear-gradient(90deg, var(--primary) 0%, var(--primary) ${pct}%, var(--muted-foreground) ${Math.min(100, pct + 1)}%, var(--muted-foreground) 100%)`,
				cls: isCurrent ? 'scale-[1.01] drop-shadow-[0_0_10px_rgba(var(--primary-rgb,255,255,255),0.5)]' : '',
				style: ''
			};
		}
		if (style === 'glow') {
			return {
				bg: `linear-gradient(90deg, var(--foreground) 0%, var(--foreground) ${pct}%, color-mix(in srgb, var(--foreground) 50%, var(--muted-foreground)) ${Math.min(100, pct + 6)}%, var(--muted-foreground) ${Math.min(100, pct + 12)}%, var(--muted-foreground) 100%)`,
				cls: isCurrent ? 'drop-shadow-[0_0_16px_rgba(var(--primary-rgb,255,255,255),0.75)]' : '',
				style: ''
			};
		}
		if (style === 'slide') {
			return {
				bg: `linear-gradient(90deg, var(--primary) 0%, var(--primary) ${pct}%, var(--muted-foreground) ${Math.min(100, pct + 1)}%, var(--muted-foreground) 100%)`,
				cls: '',
				style: ''
			};
		}
		if (style === 'fade') {
			return {
				bg: `linear-gradient(90deg, var(--foreground) 0%, var(--foreground) ${pct}%, color-mix(in srgb, var(--foreground) 50%, var(--muted-foreground)) ${Math.min(100, pct + 6)}%, var(--muted-foreground) ${Math.min(100, pct + 12)}%, var(--muted-foreground) 100%)`,
				cls: '',
				style: ''
			};
		}
		if (style === 'og') {
			return {
				bg: `linear-gradient(90deg, var(--primary) 0%, var(--primary) ${pct}%, var(--muted-foreground) ${Math.min(100, pct + 1)}%, var(--muted-foreground) 100%)`,
				cls: '',
				style: ''
			};
		}
		// 'none' / static
		const solid = isFinished || isCurrent ? 100 : 0;
		return {
			bg: `linear-gradient(90deg, var(--foreground) ${solid}%, var(--muted-foreground) ${solid}%)`,
			cls: '',
			style: ''
		};
	}

	function getSpicyLineSweepBg(index: number, currentMs: number): string {
		const timing = lineTimings[index];
		const dim = 'color-mix(in srgb, var(--foreground) 38%, transparent)';
		if (!timing || timing.endMs <= timing.startMs) return '';
		const raw = (currentMs - timing.startMs) / (timing.endMs - timing.startMs);
		if (raw <= 0) {
			return `background-image: linear-gradient(90deg, ${dim} 0%, ${dim} 100%);`;
		}
		if (raw >= 1) {
			return 'background-image: linear-gradient(90deg, var(--foreground) 0%, var(--foreground) 100%);';
		}
		const pct = Math.round(easeSwipe(raw) * 100);
		const lead = Math.max(0, pct - 4);
		const feather = Math.min(100, pct + 12);
		return `background-image: linear-gradient(90deg, var(--foreground) 0%, var(--foreground) ${lead}%, ${dim} ${feather}%, ${dim} 100%);`;
	}

	function getLineFallbackClass(isHighlight: boolean, style: LyricsAnimationStyle): string {
		if (!isHighlight) return '';
		if (style === 'spicy') return 'bg-clip-text text-transparent [-webkit-text-fill-color:transparent] font-bold drop-shadow-[0_0_14px_rgba(255,255,255,0.45)]';
		if (style === 'wave') return 'text-foreground font-bold';
		if (style === 'apple' || style === 'apple_v2') return 'text-foreground drop-shadow-[0_0_16px_rgba(255,255,255,0.35)]';
		if (style === 'karaoke') return 'text-primary font-bold';
		if (style === 'glow') return 'text-foreground drop-shadow-[0_0_20px_rgba(255,255,255,0.5)]';
		if (style === 'slide') return 'text-foreground font-bold';
		if (style === 'fade') return 'text-foreground drop-shadow-[0_0_8px_rgba(255,255,255,0.2)]';
		if (style === 'og') return 'text-foreground font-bold drop-shadow-[0_0_10px_rgba(255,255,255,0.25)]';
		return 'text-foreground font-bold';
	}

	function getLineClasses(isHighlight: boolean, isPast: boolean, dist: number, style: LyricsAnimationStyle): string {
		if (isHighlight) {
			if (style === 'spicy') return 'scale-[1.03] -translate-y-0.5 text-foreground font-bold opacity-100 blur-0 drop-shadow-[0_0_18px_rgba(255,255,255,0.28)]';
			if (style === 'wave') return 'scale-[1.03] -translate-y-0.5 text-foreground font-bold opacity-100 blur-0 drop-shadow-[0_0_16px_rgba(255,255,255,0.35)]';
			if (style === 'apple' || style === 'apple_v2') return 'scale-[1.025] -translate-y-0.5 text-foreground font-bold opacity-100 blur-0 drop-shadow-[0_0_18px_rgba(255,255,255,0.35)]';
			if (style === 'karaoke') return 'scale-100 translate-y-0 text-foreground font-bold opacity-100 blur-0 drop-shadow-[0_0_12px_rgba(var(--primary-rgb,255,255,255),0.4)]';
			if (style === 'glow') return 'scale-[1.03] -translate-y-0.5 text-foreground font-bold opacity-100 blur-0 drop-shadow-[0_0_24px_rgba(var(--primary-rgb,255,255,255),0.6)]';
			if (style === 'slide') return 'scale-100 translate-x-3 text-foreground font-bold opacity-100 blur-0 drop-shadow-[0_0_14px_rgba(255,255,255,0.35)]';
			if (style === 'fade') return 'scale-100 translate-y-0 text-foreground font-bold opacity-100 blur-0 drop-shadow-[0_0_8px_rgba(255,255,255,0.2)]';
			if (style === 'og') return 'scale-[1.03] translate-y-0 text-foreground font-bold opacity-100 blur-0 drop-shadow-[0_0_10px_rgba(255,255,255,0.25)]';
			return 'scale-100 translate-y-0 text-foreground font-bold opacity-100 blur-0';
		}

		if (isPast) {
			if (style === 'spicy') {
				if (dist === 1) return 'scale-100 translate-y-0 font-semibold text-muted-foreground/75 opacity-65 blur-[0.35px] hover:blur-none hover:opacity-95';
				if (dist === 2) return 'scale-100 translate-y-0 font-medium text-muted-foreground/55 opacity-45 blur-[0.9px] hover:blur-none hover:opacity-90';
				return 'scale-100 translate-y-0 font-medium text-muted-foreground/45 opacity-30 blur-[1.6px] hover:blur-none hover:opacity-85';
			}
			if (style === 'wave') {
				if (dist === 1) return 'scale-100 translate-y-0 font-semibold text-muted-foreground/80 opacity-75 blur-0 hover:blur-none hover:opacity-100';
				if (dist === 2) return 'scale-100 translate-y-0 font-medium text-muted-foreground/60 opacity-50 blur-[0.6px] hover:blur-none hover:opacity-90';
				if (dist === 3) return 'scale-100 translate-y-0 font-semibold text-muted-foreground/60 opacity-50 blur-[1.2px] hover:blur-none hover:opacity-85';
				return 'scale-100 translate-y-0 font-medium text-muted-foreground/50 opacity-40 blur-[1.8px] hover:blur-none hover:opacity-80';
			}
			if (style === 'apple' || style === 'apple_v2') {
				if (dist === 1) return 'scale-100 translate-y-0 font-semibold text-muted-foreground/75 opacity-70 blur-0 hover:opacity-95';
				if (dist === 2) return 'scale-100 translate-y-0 font-medium text-muted-foreground/50 opacity-45 blur-[0.4px] hover:blur-none hover:opacity-90';
				return 'scale-100 translate-y-0 font-normal text-muted-foreground/50 opacity-45 blur-[0.8px] hover:blur-none hover:opacity-85';
			}
			if (style === 'karaoke') {
				return 'scale-100 translate-y-0 font-medium text-muted-foreground/45 opacity-45 blur-0 hover:opacity-85';
			}
			if (style === 'glow') {
				if (dist === 1) return 'scale-100 translate-y-0 font-bold text-muted-foreground/70 opacity-65 blur-0 hover:opacity-90';
				return 'scale-100 translate-y-0 font-medium text-muted-foreground/40 opacity-30 blur-[1px] hover:blur-none hover:opacity-80';
			}
			if (style === 'slide') {
				return 'translate-x-0 font-medium text-muted-foreground/50 opacity-40 blur-0 hover:opacity-85';
			}
			if (style === 'fade') {
				if (dist === 1) return 'scale-100 translate-y-0 font-semibold text-muted-foreground/75 opacity-65 blur-0 hover:opacity-90';
				return 'scale-100 translate-y-0 font-medium text-muted-foreground/40 opacity-35 blur-0 hover:opacity-80';
			}
			if (style === 'og') {
				return 'scale-100 translate-y-0 font-semibold text-muted-foreground/60 opacity-60 blur-0 hover:opacity-90';
			}
			return 'scale-100 translate-y-0 font-normal text-muted-foreground/40 opacity-40 blur-0 hover:opacity-80';
		}

		// Upcoming lines
		if (style === 'spicy') {
			if (dist === 1) return 'scale-100 translate-y-0 font-semibold text-muted-foreground/80 opacity-65 blur-[0.35px] hover:blur-none hover:opacity-95';
			if (dist === 2) return 'scale-100 translate-y-0 font-medium text-muted-foreground/60 opacity-45 blur-[0.9px] hover:blur-none hover:opacity-90';
			return 'scale-100 translate-y-0 font-medium text-muted-foreground/50 opacity-30 blur-[1.6px] hover:blur-none hover:opacity-85';
		}
		if (style === 'wave') {
			if (dist === 1) return 'scale-100 translate-y-0 font-semibold text-muted-foreground/80 opacity-75 blur-0 hover:blur-none hover:opacity-100';
			if (dist === 2) return 'scale-100 translate-y-0 font-medium text-muted-foreground/60 opacity-50 blur-[0.6px] hover:blur-none hover:opacity-90';
			if (dist === 3) return 'scale-100 translate-y-0 font-semibold text-muted-foreground/60 opacity-50 blur-[1.2px] hover:blur-none hover:opacity-85';
			return 'scale-100 translate-y-0 font-medium text-muted-foreground/50 opacity-40 blur-[1.8px] hover:blur-none hover:opacity-80';
		}
		if (style === 'apple' || style === 'apple_v2') {
			if (dist === 1) return 'scale-100 translate-y-0 font-semibold text-muted-foreground/80 opacity-75 blur-0 hover:opacity-100';
			if (dist === 2) return 'scale-100 translate-y-0 font-medium text-muted-foreground/55 opacity-50 blur-[0.4px] hover:blur-none hover:opacity-90';
			return 'scale-100 translate-y-0 font-normal text-muted-foreground/55 opacity-45 blur-[0.8px] hover:blur-none hover:opacity-85';
		}
		if (style === 'karaoke') {
			return 'scale-100 translate-y-0 font-medium text-muted-foreground/65 opacity-65 blur-0 hover:opacity-90';
		}
		if (style === 'glow') {
			if (dist === 1) return 'scale-100 translate-y-0 font-bold text-muted-foreground/75 opacity-70 blur-0 hover:opacity-95';
			return 'scale-100 translate-y-0 font-medium text-muted-foreground/45 opacity-35 blur-[1px] hover:blur-none hover:opacity-85';
		}
		if (style === 'slide') {
			return 'translate-x-0 font-medium text-muted-foreground/60 opacity-55 blur-0 hover:opacity-90';
		}
		if (style === 'fade') {
			if (dist === 1) return 'scale-100 translate-y-0 font-semibold text-muted-foreground/80 opacity-70 blur-0 hover:opacity-95';
			return 'scale-100 translate-y-0 font-medium text-muted-foreground/45 opacity-40 blur-0 hover:opacity-85';
		}
		if (style === 'og') {
			return 'scale-100 translate-y-0 font-semibold text-muted-foreground/75 opacity-75 blur-0 hover:opacity-100';
		}
		return 'scale-100 translate-y-0 font-normal text-muted-foreground/55 opacity-55 blur-0 hover:opacity-85';
	}
	function shouldShowTranslation(mainText: string, translationText?: string | null): boolean {
		if (!translationText || !translationText.trim()) return false;
		if (!prefs.hideChineseTranslationsForEnglish) return true;

		// Check if translation contains Chinese characters
		const hasChineseChars = /[\u4e00-\u9fff\u3400-\u4dbf]/.test(translationText);
		if (!hasChineseChars) return true;

		// Check if main line contains Chinese characters
		const mainHasChinese = /[\u4e00-\u9fff\u3400-\u4dbf]/.test(mainText);
		// Check if main line contains English/Latin characters
		const mainHasLatin = /[a-zA-Z]/.test(mainText);

		// Hide only if the main line is in English/Latin and has no Chinese characters
		if (mainHasLatin && !mainHasChinese) {
			return false;
		}

		return true;
	}
</script>

<div class="relative flex min-h-0 flex-1 flex-col overflow-hidden">


	<!-- svelte-ignore a11y_no_static_element_interactions -- handlers only detect scroll intent -->
	<div
		bind:this={scroller}
		onwheel={onUserScroll}
		ontouchmove={onUserScroll}
		onpointerdown={onUserScroll}
		class="lyrics-scroller min-h-0 flex-1 overflow-y-auto {compact
			? 'px-3 py-1 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden'
			: expanded
				? 'px-10 py-6'
				: 'px-5 py-4'}"
		style="mask-image: linear-gradient(to bottom, transparent 0%, black 6%, black 94%, transparent 100%); -webkit-mask-image: linear-gradient(to bottom, transparent 0%, black 6%, black 94%, transparent 100%);"
	>
		{#if loading}
			<div class="space-y-3">
				{#each { length: 8 } as _, i (i)}
					<div class="h-5 animate-pulse rounded bg-muted" style="width:{55 + ((i * 17) % 40)}%"></div>
				{/each}
			</div>
		{:else if lyrics && lyrics.synced}
			<!-- BetterLyrics-style dynamic vertical spacing: tight padding on sidebar/compact, expansive on fullscreen -->
			<div class="{compact ? 'py-4' : expanded ? 'py-[25vh] mx-auto max-w-3xl' : 'py-8'}">
				{#each lyrics.lines as line, i (i)}
					{@const timing = lineTimings[i]}
					{@const appleV2Timing = appleV2LineTimings[i]}
					{@const isActive = activeIndices.includes(i)}
					{@const isLingered = lingeredIndices.includes(i)}
					{@const isHighlight = isActive || isLingered}
					{@const isPast = timing ? posMs >= timing.endMs + lingerMs : false}
					{@const dist = isHighlight
						? 0
						: activeIndices.length > 0
							? Math.min(...activeIndices.map((a) => Math.abs(i - a)))
							: scrollTargetIndex >= 0
								? Math.abs(i - scrollTargetIndex)
								: 99}
					<button
						data-line={i}
						onclick={() => seekTo(line)}
						style="font-family: var(--font-lyrics, var(--font-heading, inherit));"
						class="group/lyric-line block w-full origin-left cursor-pointer text-left leading-snug transition-[transform,opacity,filter] duration-300 ease-out hover:text-foreground
							{expanded ? 'py-3.5 text-3xl sm:text-4xl' : compact ? 'py-1 text-sm' : 'py-2.5 text-xl'}
							{getLineClasses(isHighlight, isPast, dist, currentAnimStyle)}"
					>
						{#if currentAnimStyle === 'apple_v2' && appleV2Timing}
							{#if isHighlight}
								<span class="whitespace-pre-wrap">
									{#each appleV2Timing.graphemes as grapheme, glyphIndex (glyphIndex)}
										{@const progress = appleV2GraphemeProgress(grapheme, posMs)}
										<span
											class="bg-clip-text text-transparent [-webkit-text-fill-color:transparent] {progress > 0 && progress < 1
												? 'drop-shadow-[0_0_9px_rgba(255,255,255,0.55)]'
												: ''}"
											style="background-image: {getAppleV2GraphemeBackground(progress)}"
										>
											{grapheme.text}
										</span>
									{/each}
								</span>
							{:else}
								<span class="whitespace-pre-wrap {isPast ? 'text-muted-foreground/40' : 'text-muted-foreground/70'}">
									{appleV2Timing.text}
								</span>
							{/if}
						{:else if line.words && line.words.length > 0}
							<!-- Word-by-Word Animation Sweep with selectable styles -->
							<span class="inline-flex flex-wrap items-baseline">
								{#each line.words as word, wIdx (wIdx)}
									{@const isWordEnd = word.text.endsWith(' ')}
									{@const cleanText = word.text.trimEnd()}
									{#if isHighlight}
										{@const renderInfo = getWordRenderInfo(word, posMs, currentAnimStyle)}
										<span
											class="inline-block bg-clip-text text-transparent [-webkit-text-fill-color:transparent] {currentAnimStyle === 'spicy' ? '' : 'transition-transform duration-100 ease-out'} {isWordEnd
												? 'mr-[0.26em]'
												: ''} {renderInfo.cls}"
											style="background-image: {renderInfo.bg}; {renderInfo.style}"
										>
											{cleanText}
										</span>
									{:else}
										<span
											class="inline-block {isWordEnd ? 'mr-[0.26em]' : ''} {isPast
												? 'text-muted-foreground/40'
												: 'text-muted-foreground/70'}"
										>
											{cleanText}
										</span>
									{/if}
								{/each}
							</span>
						{:else}
							<span
								class="{getLineFallbackClass(isHighlight, currentAnimStyle)}"
								style={isHighlight && currentAnimStyle === 'spicy' ? getSpicyLineSweepBg(i, posMs) : undefined}
							>
								{line.text || '♪'}
							</span>
						{/if}

						<!-- Translation line rendering -->
						{#if line.translation && shouldShowTranslation(line.text, line.translation)}
							<p
								class="mt-1 text-sm font-normal italic tracking-wide transition-opacity {isHighlight
									? 'text-foreground/80 opacity-90'
									: 'text-muted-foreground/50 opacity-60'}"
							>
								{line.translation}
							</p>
						{/if}
					</button>
				{/each}
			</div>
		{:else if lyrics}
			<div
				style="font-family: var(--font-lyrics, var(--font-heading, inherit));"
				class="space-y-3 leading-relaxed text-foreground/90 {expanded
					? 'mx-auto max-w-3xl text-2xl py-12 space-y-5 font-bold'
					: compact
						? 'text-xs py-2'
						: 'text-[16px] py-4 font-semibold'}"
			>
				{#each lyrics.lines as line, i (i)}
					{#if line.text}
						<div class="transition-opacity hover:opacity-100 opacity-80">
							<p>{line.text}</p>
							{#if line.translation && shouldShowTranslation(line.text, line.translation)}
								<p class="text-xs italic text-muted-foreground mt-1">{line.translation}</p>
							{/if}
						</div>
					{:else}
						<div class="h-4"></div>
					{/if}
				{/each}
			</div>
		{:else}
			<div class="py-8 text-center flex flex-col items-center gap-2">
				<p class="text-sm text-muted-foreground">No lyrics found for this track.</p>
				{#if !loading && playback.now}
					<button
						onclick={openSelector}
						class="px-3 py-1.5 rounded-lg bg-muted/60 hover:bg-muted text-xs font-medium text-foreground transition-colors inline-flex items-center gap-1.5"
					>
						<svg class="w-3.5 h-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor">
							<path
								stroke-linecap="round"
								stroke-linejoin="round"
								stroke-width="2"
								d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"
							/>
						</svg>
						Search other lyric sources
					</button>
				{/if}
			</div>
		{/if}
	</div>

	<!-- Bottom Dock / Toolbar -->
	{#if lyrics && !loading && (!compact || lyrics.source === 'Unison' || lyrics.source === 'Karaoke Mugen / kara.moe')}
		<div class="flex items-center justify-between border-t border-border/40 px-4 py-2 text-xs text-muted-foreground">
			<div class="flex items-center gap-2.5">
				{#if lyrics.source === 'Unison'}
					<a
						href="https://unison.boidu.dev"
						target="_blank"
						rel="external noreferrer"
						class="hover:text-foreground underline underline-offset-2"
					>Lyrics from Unison</a>
				{:else}
					<span>{lyrics.source.startsWith('Source:') ? lyrics.source : `Lyrics from ${lyrics.source}`}</span>
				{/if}
				{#if !compact}
					<button
						onclick={openSelector}
						class="hover:text-foreground inline-flex items-center gap-1 transition-colors px-1.5 py-0.5 rounded hover:bg-foreground/5 text-[11px]"
						title="Change lyrics / search other sources"
					>
						<svg class="w-3 h-3" fill="none" viewBox="0 0 24 24" stroke="currentColor">
							<path
								stroke-linecap="round"
								stroke-linejoin="round"
								stroke-width="2"
								d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"
							/>
						</svg>
						Change source
					</button>
				{/if}
			</div>
			{#if !compact}
				<LyricsSyncDock />
			{/if}
		</div>
	{/if}
</div>

