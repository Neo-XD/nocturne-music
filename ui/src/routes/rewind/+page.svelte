<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { HugeiconsIcon } from '@hugeicons/svelte';
	import {
		ArrowLeft01Icon,
		ArrowRight01Icon,
		Download04Icon,
		MusicNote01Icon,
		PauseIcon,
		PlayIcon,
		UserIcon,
		Cancel01Icon
	} from '@hugeicons/core-free-icons';
	import * as api from '$lib/api';
	import type { LastfmStats, LocalStats, SongItem } from '$lib/api';
	import { getPeakTimeOfDay } from '$lib/rewind';
	import { thumb } from '$lib/thumb';
	import { toast } from '$lib/player.svelte';

	const SLIDE_COUNT = 5;
	const AUTO_MS = 7000;
	const YEAR = new Date().getFullYear();

	const THEMES = [
		{ id: 'violet', label: 'Violet', color: '#8b5cf6', a: '#5b21b6', b: '#9f1239', accent: '#c4b5fd', glowA: 'rgba(139, 92, 246, 0.36)', glowB: 'rgba(225, 29, 72, 0.24)' },
		{ id: 'crimson', label: 'Crimson', color: '#f43f5e', a: '#9f1239', b: '#c2410c', accent: '#fda4af', glowA: 'rgba(225, 29, 72, 0.34)', glowB: 'rgba(249, 115, 22, 0.22)' },
		{ id: 'midnight', label: 'Midnight', color: '#38bdf8', a: '#0369a1', b: '#4338ca', accent: '#7dd3fc', glowA: 'rgba(56, 189, 248, 0.30)', glowB: 'rgba(99, 102, 241, 0.28)' },
		{ id: 'emerald', label: 'Emerald', color: '#10b981', a: '#047857', b: '#0e7490', accent: '#6ee7b7', glowA: 'rgba(16, 185, 129, 0.30)', glowB: 'rgba(6, 182, 212, 0.22)' },
		{ id: 'mono', label: 'Mono', color: '#a1a1aa', a: '#27272a', b: '#52525b', accent: '#fafafa', glowA: 'rgba(255, 255, 255, 0.14)', glowB: 'rgba(160, 160, 160, 0.10)' }
	] as const;

	let loading = $state(true);
	let localStats = $state<LocalStats | null>(null);
	let lastfmStats = $state<LastfmStats | null>(null);
	let source = $state<'local' | 'lastfm'>('local');

	let current = $state(0);
	let paused = $state(false);
	let progress = $state(0);
	let themeIdx = $state(0);
	let exporting = $state(false);

	let slideStart = 0;
	let elapsedBeforePause = 0;
	let rafId = 0;

	const theme = $derived(THEMES[themeIdx]);
	const hasLocal = $derived((localStats?.totalPlays ?? 0) > 0);
	const hasLastfm = $derived(
		!!lastfmStats && ((lastfmStats.topArtists?.length ?? 0) > 0 || (lastfmStats.topTracks?.length ?? 0) > 0)
	);
	const hasBoth = $derived(hasLocal && hasLastfm);
	const hasData = $derived(source === 'local' ? hasLocal : hasLastfm);

	const summary = $derived.by(() => {
		if (source === 'local' && localStats) {
			const topArtist = localStats.topArtists[0] ?? null;
			const topSongEntry = localStats.topSongs[0] ?? null;
			const topTrackArt = topSongEntry ? thumb(topSongEntry.song.thumbnail, 600) : undefined;
			const hours = Math.floor(localStats.totalDurationSecs / 3600);
			const mins = Math.floor((localStats.totalDurationSecs % 3600) / 60);
			const totalMins = Math.round(localStats.totalDurationSecs / 60);
			const peak = getPeakTimeOfDay(localStats.hourlyPlays, localStats.recentPlays);
			return {
				totalPlays: localStats.totalPlays,
				totalMins,
				durationLabel: hours > 0 ? `${hours}h ${mins}m` : `${mins}m`,
				uniqueTracks: localStats.uniqueTracks,
				uniqueArtists: localStats.uniqueArtists,
				topArtist: topArtist ? { name: topArtist.name, playCount: topArtist.playCount, image: topTrackArt } : null,
				topTrack: topSongEntry
					? {
							title: topSongEntry.song.title,
							artist: topSongEntry.song.artists,
							playCount: topSongEntry.playCount,
							image: topTrackArt,
							song: topSongEntry.song
						}
					: null,
				topArtists: localStats.topArtists.slice(0, 5).map((a) => ({
					name: a.name,
					playCount: a.playCount
				})),
				topTracks: localStats.topSongs.slice(0, 5).map((t) => ({
					title: t.song.title,
					artist: t.song.artists,
					playCount: t.playCount,
					image: thumb(t.song.thumbnail, 120),
					song: t.song
				})),
				hourlyPlays: localStats.hourlyPlays,
				peakLabel: peak.label,
				peakHour: peak.peakHour
			};
		}
		if (source === 'lastfm' && lastfmStats) {
			const topArtist = lastfmStats.topArtists[0] ?? null;
			const topTrack = lastfmStats.topTracks[0] ?? null;
			const totalPlays = lastfmStats.topTracks.reduce((acc, t) => acc + (t.playCount ?? 0), 0);
			return {
				totalPlays,
				totalMins: totalPlays * 3,
				durationLabel: `${Math.round((totalPlays * 3) / 60)}h ${(totalPlays * 3) % 60}m`,
				uniqueTracks: lastfmStats.topTracks.length,
				uniqueArtists: lastfmStats.topArtists.length,
				topArtist: topArtist
					? { name: topArtist.name, playCount: topArtist.playCount, image: topArtist.image }
					: null,
				topTrack: topTrack
					? {
							title: topTrack.name,
							artist: topTrack.artist ?? '',
							playCount: topTrack.playCount,
							image: topTrack.image,
							song: null as SongItem | null
						}
					: null,
				topArtists: lastfmStats.topArtists.slice(0, 5).map((a) => ({
					name: a.name,
					playCount: a.playCount
				})),
				topTracks: lastfmStats.topTracks.slice(0, 5).map((t) => ({
					title: t.name,
					artist: t.artist ?? '',
					playCount: t.playCount,
					image: t.image,
					song: null as SongItem | null
				})),
				hourlyPlays: [] as number[],
				peakLabel: 'Last.fm 12mo',
				peakHour: null as number | null
			};
		}
		return null;
	});

	const maxHour = $derived(
		summary?.hourlyPlays?.length ? Math.max(1, ...summary.hourlyPlays) : 1
	);

	function formatHour(h: number): string {
		if (h === 0) return '12 AM';
		if (h < 12) return `${h} AM`;
		if (h === 12) return '12 PM';
		return `${h - 12} PM`;
	}

	function go(index: number) {
		const next = Math.max(0, Math.min(SLIDE_COUNT - 1, index));
		current = next;
		elapsedBeforePause = 0;
		progress = 0;
		slideStart = performance.now();
	}

	function prev() {
		if (current > 0) go(current - 1);
	}

	function next() {
		if (current < SLIDE_COUNT - 1) go(current + 1);
	}

	function togglePause() {
		if (paused) {
			paused = false;
			slideStart = performance.now();
		} else {
			paused = true;
			elapsedBeforePause += performance.now() - slideStart;
		}
	}

	function cycleTheme() {
		themeIdx = (themeIdx + 1) % THEMES.length;
	}

	function handleStageClick(e: MouseEvent) {
		const target = e.target as HTMLElement;
		if (target.closest('button') || target.closest('a')) return;
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const relX = (e.clientX - rect.left) / Math.max(1, rect.width);
		if (relX < 0.25) prev();
		else if (relX > 0.75) next();
	}

	function handleKeydown(e: KeyboardEvent) {
		if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return;
		if (e.key === 'ArrowRight') {
			e.preventDefault();
			next();
		} else if (e.key === 'ArrowLeft') {
			e.preventDefault();
			prev();
		} else if (e.key === ' ') {
			e.preventDefault();
			togglePause();
		} else if (e.key === 'Escape') {
			e.preventDefault();
			goto('/stats');
		}
	}

	async function quickPlay(song: SongItem | null) {
		if (!song) return;
		try {
			await api.play(song);
			toast.success(`Playing ${song.title}`);
		} catch {
			toast.error('Could not start playback');
		}
	}

	function loadImage(src: string): Promise<HTMLImageElement | null> {
		return new Promise((resolve) => {
			const img = new Image();
			img.crossOrigin = 'anonymous';
			img.onload = () => resolve(img);
			img.onerror = () => resolve(null);
			img.src = src;
		});
	}

	async function downloadCardPng() {
		if (!summary || exporting) return;
		exporting = true;
		try {
			const w = 1080;
			const h = 1350;
			const canvas = document.createElement('canvas');
			canvas.width = w;
			canvas.height = h;
			const ctx = canvas.getContext('2d');
			if (!ctx) throw new Error('Canvas unavailable');

			ctx.fillStyle = '#07070a';
			ctx.fillRect(0, 0, w, h);

			const gradA = ctx.createRadialGradient(w * 0.2, h * 0.18, 40, w * 0.2, h * 0.18, 720);
			gradA.addColorStop(0, theme.a);
			gradA.addColorStop(1, 'rgba(7,7,10,0)');
			ctx.fillStyle = gradA;
			ctx.fillRect(0, 0, w, h);

			const gradB = ctx.createRadialGradient(w * 0.85, h * 0.82, 40, w * 0.85, h * 0.82, 680);
			gradB.addColorStop(0, theme.b);
			gradB.addColorStop(1, 'rgba(7,7,10,0)');
			ctx.fillStyle = gradB;
			ctx.fillRect(0, 0, w, h);

			ctx.strokeStyle = 'rgba(255,255,255,0.16)';
			ctx.lineWidth = 3;
			ctx.beginPath();
			ctx.roundRect(64, 64, w - 128, h - 128, 48);
			ctx.fillStyle = 'rgba(12,12,16,0.68)';
			ctx.fill();
			ctx.stroke();

			ctx.fillStyle = 'rgba(255,255,255,0.72)';
			ctx.font = '700 26px "Segoe UI", system-ui, sans-serif';
			ctx.fillText(`NOCTURNE REWIND · ${YEAR}`, 124, 154);

			ctx.fillStyle = 'rgba(255,255,255,0.52)';
			ctx.font = '600 22px "Segoe UI", system-ui, sans-serif';
			ctx.fillText('TOTAL LISTENING', 124, 240);

			ctx.fillStyle = '#fafafa';
			ctx.font = '800 116px "Segoe UI", system-ui, sans-serif';
			ctx.fillText(summary.durationLabel, 124, 362);

			ctx.fillStyle = theme.accent;
			ctx.font = '600 30px "Segoe UI", system-ui, sans-serif';
			ctx.fillText(`${summary.totalPlays.toLocaleString()} plays · ${summary.uniqueTracks} tracks · ${summary.uniqueArtists} artists`, 124, 422);

			const artUrl = summary.topTrack?.image;
			if (artUrl) {
				let artImg: HTMLImageElement | null = await loadImage(artUrl);
				if (!artImg) {
					try {
						const dataUrl = await api.fetchImageDataUrl(artUrl);
						artImg = await loadImage(dataUrl);
					} catch {
						artImg = null;
					}
				}
				if (artImg) {
					ctx.save();
					ctx.beginPath();
					ctx.roundRect(124, 490, 260, 260, 32);
					ctx.clip();
					ctx.drawImage(artImg, 124, 490, 260, 260);
					ctx.restore();
				}
			}

			const drawField = (label: string, value: string, x: number, y: number, maxW: number) => {
				ctx.fillStyle = 'rgba(255,255,255,0.5)';
				ctx.font = '600 20px "Segoe UI", system-ui, sans-serif';
				ctx.fillText(label.toUpperCase(), x, y);
				ctx.fillStyle = '#fafafa';
				ctx.font = '700 36px "Segoe UI", system-ui, sans-serif';
				const clipped = value.length > 26 ? value.slice(0, 25) + '…' : value;
				ctx.fillText(clipped, x, y + 48, maxW);
			};

			drawField('Top Artist', summary.topArtist?.name ?? '—', 424, 540, 520);
			drawField('Top Track', summary.topTrack?.title ?? '—', 424, 650, 520);

			ctx.strokeStyle = 'rgba(255,255,255,0.12)';
			ctx.lineWidth = 2;
			ctx.beginPath();
			ctx.moveTo(124, 830);
			ctx.lineTo(w - 124, 830);
			ctx.stroke();

			ctx.fillStyle = 'rgba(255,255,255,0.5)';
			ctx.font = '600 22px "Segoe UI", system-ui, sans-serif';
			ctx.fillText('TOP TRACKS', 124, 895);

			summary.topTracks.slice(0, 5).forEach((t, i) => {
				const ry = 955 + i * 56;
				ctx.fillStyle = theme.accent;
				ctx.font = '700 26px "Segoe UI", system-ui, sans-serif';
				ctx.fillText(`${i + 1}`, 124, ry);
				ctx.fillStyle = '#fafafa';
				ctx.font = '600 28px "Segoe UI", system-ui, sans-serif';
				const name = t.title.length > 34 ? t.title.slice(0, 33) + '…' : t.title;
				ctx.fillText(name, 174, ry, 620);
				ctx.fillStyle = 'rgba(255,255,255,0.5)';
				ctx.font = '500 24px "Segoe UI", system-ui, sans-serif';
				ctx.fillText(`${t.playCount}`, w - 180, ry);
			});

			ctx.fillStyle = 'rgba(255,255,255,0.42)';
			ctx.font = '600 20px "Segoe UI", system-ui, sans-serif';
			const peakNote = summary.peakHour !== null ? `${summary.peakLabel} · ${formatHour(summary.peakHour)}` : summary.peakLabel;
			ctx.fillText(`PEAK · ${peakNote.toUpperCase()} · NOCTURNE MUSIC`, 124, h - 118);

			const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/png'));
			if (!blob) throw new Error('PNG encoding failed');
			const url = URL.createObjectURL(blob);
			const a = document.createElement('a');
			a.href = url;
			a.download = `nocturne-rewind-${YEAR}.png`;
			a.click();
			setTimeout(() => URL.revokeObjectURL(url), 1000);
			toast.success('Saved Rewind story card');
		} catch {
			toast.error('Could not export card image');
		} finally {
			exporting = false;
		}
	}

	function tick(now: number) {
		if (!loading && hasData && !paused) {
			const elapsed = elapsedBeforePause + (now - slideStart);
			progress = Math.min(1, elapsed / AUTO_MS);
			if (elapsed >= AUTO_MS) {
				if (current < SLIDE_COUNT - 1) {
					go(current + 1);
				} else {
					paused = true;
					progress = 1;
				}
			}
		}
		rafId = requestAnimationFrame(tick);
	}

	async function loadData() {
		loading = true;
		try {
			const [localRes, lfmStatus] = await Promise.all([
				api.getLocalStats(365).catch(() => null),
				api.lastfmStatus().catch(() => null)
			]);
			localStats = localRes;
			if (lfmStatus?.connected) {
				lastfmStats = await api.getLastfmStats('12month').catch(() => null);
			}
			const localHas = (localRes?.totalPlays ?? 0) > 0;
			const lfmHas =
				!!lastfmStats &&
				((lastfmStats.topArtists?.length ?? 0) > 0 || (lastfmStats.topTracks?.length ?? 0) > 0);
			if (!localHas && lfmHas) source = 'lastfm';
			else source = 'local';
		} finally {
			loading = false;
			slideStart = performance.now();
			elapsedBeforePause = 0;
		}
	}

	onMount(() => {
		void loadData();
		rafId = requestAnimationFrame(tick);
		return () => cancelAnimationFrame(rafId);
	});
</script>

<svelte:window onkeydown={handleKeydown} />

<div
	class="relative flex h-full min-h-[calc(100vh-8rem)] w-full flex-col overflow-hidden bg-[#060608] text-foreground"
	style="--rw-glow-a: {theme.glowA}; --rw-glow-b: {theme.glowB}; --rw-accent: {theme.accent};"
>
	<!-- Ambient dynamic backdrop -->
	<div
		class="pointer-events-none absolute inset-0 transition-all duration-700"
		style="background: radial-gradient(60% 55% at 18% 22%, var(--rw-glow-a), transparent 70%), radial-gradient(50% 50% at 84% 72%, var(--rw-glow-b), transparent 72%); filter: blur(32px);"
	></div>

	<div class="relative z-10 mx-auto flex w-full max-w-6xl flex-1 flex-col gap-4 px-6 py-5">
		<!-- Top bar -->
		<header class="flex flex-wrap items-center gap-4">
			<div class="flex items-center gap-2.5 shrink-0">
				<span class="rounded-full border border-white/15 bg-white/5 px-3 py-1 text-[11px] font-bold uppercase tracking-[0.14em] text-white backdrop-blur-md">
					Nocturne Rewind · {YEAR}
				</span>
				{#if hasBoth}
					<div class="flex items-center rounded-full border border-white/10 bg-white/5 p-0.5 text-[11px] backdrop-blur-md">
						<button
							type="button"
							onclick={() => { source = 'local'; go(0); }}
							class="cursor-pointer rounded-full px-2.5 py-1 font-medium transition-colors {source === 'local' ? 'bg-white text-black' : 'text-white/65 hover:text-white'}"
						>
							Local
						</button>
						<button
							type="button"
							onclick={() => { source = 'lastfm'; go(0); }}
							class="cursor-pointer rounded-full px-2.5 py-1 font-medium transition-colors {source === 'lastfm' ? 'bg-white text-black' : 'text-white/65 hover:text-white'}"
						>
							Last.fm
						</button>
					</div>
				{/if}
			</div>

			{#if hasData && !loading}
				<div class="flex flex-1 items-center gap-1.5 px-2 min-w-[160px]">
					{#each Array(SLIDE_COUNT) as _, i (i)}
						<button
							type="button"
							aria-label="Go to slide {i + 1}"
							onclick={() => go(i)}
							class="relative h-1 flex-1 cursor-pointer overflow-hidden rounded-full bg-white/15 transition-transform hover:scale-y-150"
						>
							<div
								class="h-full rounded-full bg-white transition-[width] duration-75"
								style="width: {i < current ? 100 : i === current ? Math.round(progress * 100) : 0}%;"
							></div>
						</button>
					{/each}
				</div>
			{/if}

			<div class="ml-auto flex items-center gap-2 shrink-0">
				{#if hasData && !loading}
					<button
						type="button"
						onclick={togglePause}
						class="inline-flex cursor-pointer items-center gap-1.5 rounded-full border border-white/12 bg-white/5 px-3 py-1.5 text-xs font-medium text-white backdrop-blur-md transition-colors hover:bg-white/12"
						title="Space to pause or resume"
					>
						<HugeiconsIcon icon={paused ? PlayIcon : PauseIcon} class="h-3.5 w-3.5" />
						<span>{paused ? 'Resume' : 'Pause'}</span>
					</button>
					<button
						type="button"
						onclick={cycleTheme}
						class="inline-flex cursor-pointer items-center gap-1.5 rounded-full border border-white/12 bg-white/5 px-3 py-1.5 text-xs font-medium text-white backdrop-blur-md transition-colors hover:bg-white/12"
					>
						<span class="h-2.5 w-2.5 rounded-full" style="background: {theme.color};"></span>
						<span>{theme.label}</span>
					</button>
				{/if}
				<button
					type="button"
					onclick={() => goto('/stats')}
					class="inline-flex cursor-pointer items-center justify-center rounded-full border border-white/12 bg-white/5 p-1.5 text-white/80 backdrop-blur-md transition-colors hover:bg-white/12 hover:text-white"
					aria-label="Close Rewind"
				>
					<HugeiconsIcon icon={Cancel01Icon} class="h-4 w-4" />
				</button>
			</div>
		</header>

		<!-- Main stage -->
		{#if loading}
			<div class="flex flex-1 flex-col items-center justify-center gap-3 text-white/60">
				<div class="h-8 w-8 animate-spin rounded-full border-2 border-white border-t-transparent"></div>
				<p class="text-sm font-medium">Building your {YEAR} Rewind…</p>
			</div>
		{:else if !hasData || !summary}
			<div class="flex flex-1 flex-col items-center justify-center gap-4 rounded-3xl border border-white/10 bg-white/[0.04] p-12 text-center backdrop-blur-xl">
				<HugeiconsIcon icon={MusicNote01Icon} class="h-12 w-12 text-white/35" />
				<div class="space-y-1.5">
					<h1 class="text-2xl font-bold tracking-tight text-white">No listening history yet</h1>
					<p class="max-w-md text-sm text-white/60">
						Play some tracks in Nocturne (or connect Last.fm in Settings) to unlock your {YEAR} Rewind story.
					</p>
				</div>
				<button
					type="button"
					onclick={() => goto('/')}
					class="cursor-pointer rounded-full bg-white px-5 py-2 text-sm font-semibold text-black transition-opacity hover:opacity-90"
				>
					Explore Music
				</button>
			</div>
		{:else}
			<!-- svelte-ignore a11y_click_events_have_key_events -->
			<!-- svelte-ignore a11y_no_static_element_interactions -->
			<div
				onclick={handleStageClick}
				class="relative flex flex-1 min-h-0 flex-col justify-center"
			>
				{#if current === 0}
					<!-- Slide 1: Intro & Total Listening Time -->
					<div class="grid flex-1 grid-cols-1 gap-4 md:grid-cols-3">
						<div class="flex flex-col justify-between rounded-3xl border border-white/12 bg-white/[0.05] p-8 shadow-2xl backdrop-blur-2xl md:col-span-2">
							<div>
								<div class="text-xs font-semibold uppercase tracking-[0.14em] text-white/55">Your Year in Sound</div>
								<h1 class="mt-2 text-3xl font-bold tracking-tight text-white">You lived inside the music.</h1>
								<div class="mt-6 text-6xl font-extrabold tracking-tighter text-white tabular-nums sm:text-8xl">
									{summary.durationLabel}
								</div>
								<p class="mt-2 text-sm text-white/60">
									across <span class="font-semibold text-white">{summary.totalPlays.toLocaleString()}</span> plays in {YEAR}
								</p>
							</div>
							<div class="mt-8 grid grid-cols-3 gap-3">
								<div class="rounded-2xl border border-white/10 bg-white/[0.04] p-4">
									<div class="text-2xl font-bold text-white tabular-nums">{summary.totalPlays.toLocaleString()}</div>
									<div class="text-xs text-white/55">Total Plays</div>
								</div>
								<div class="rounded-2xl border border-white/10 bg-white/[0.04] p-4">
									<div class="text-2xl font-bold text-white tabular-nums">{summary.uniqueTracks.toLocaleString()}</div>
									<div class="text-xs text-white/55">Unique Tracks</div>
								</div>
								<div class="rounded-2xl border border-white/10 bg-white/[0.04] p-4">
									<div class="text-2xl font-bold text-white tabular-nums">{summary.uniqueArtists.toLocaleString()}</div>
									<div class="text-xs text-white/55">Unique Artists</div>
								</div>
							</div>
						</div>
						<div class="flex flex-col justify-between rounded-3xl border border-white/12 bg-white/[0.05] p-6 backdrop-blur-2xl">
							<div class="text-xs font-semibold uppercase tracking-[0.14em] text-white/55">Highlights</div>
							<div class="space-y-4">
								<div class="rounded-2xl border border-white/10 bg-white/[0.04] p-4">
									<div class="text-[11px] uppercase tracking-wider text-white/50">#1 Artist</div>
									<div class="mt-1 truncate text-xl font-bold text-white">{summary.topArtist?.name ?? '—'}</div>
								</div>
								<div class="rounded-2xl border border-white/10 bg-white/[0.04] p-4">
									<div class="text-[11px] uppercase tracking-wider text-white/50">#1 Track</div>
									<div class="mt-1 truncate text-xl font-bold text-white">{summary.topTrack?.title ?? '—'}</div>
								</div>
								<div class="rounded-2xl border border-white/10 bg-white/[0.04] p-4">
									<div class="text-[11px] uppercase tracking-wider text-white/50">Listening Vibe</div>
									<div class="mt-1 text-xl font-bold" style="color: var(--rw-accent);">{summary.peakLabel}</div>
								</div>
							</div>
						</div>
					</div>
				{:else if current === 1}
					<!-- Slide 2: Top Artist -->
					<div class="grid flex-1 grid-cols-1 items-center gap-8 rounded-3xl border border-white/12 bg-white/[0.05] p-8 shadow-2xl backdrop-blur-2xl md:grid-cols-[320px_1fr]">
						<div class="relative aspect-square overflow-hidden rounded-3xl border border-white/15 shadow-2xl" style="background: radial-gradient(circle at 30% 25%, {theme.color}, transparent 60%), #111118;">
							{#if summary.topArtist?.image}
								<img src={summary.topArtist.image} alt={summary.topArtist.name} class="h-full w-full object-cover" />
							{:else}
								<div class="flex h-full w-full items-center justify-center">
									<HugeiconsIcon icon={UserIcon} class="h-24 w-24 text-white/60" />
								</div>
							{/if}
							<span class="absolute bottom-4 left-4 rounded-full border border-white/20 bg-black/55 px-3 py-1 text-xs font-semibold text-white backdrop-blur-md">
								#1 of {YEAR}
							</span>
						</div>
						<div class="space-y-4">
							<div class="text-xs font-semibold uppercase tracking-[0.14em] text-white/55">Your #1 Artist</div>
							<h2 class="text-5xl font-extrabold tracking-tight text-white sm:text-6xl">
								{summary.topArtist?.name ?? 'Unknown Artist'}
							</h2>
							<p class="max-w-lg text-base text-white/65 leading-relaxed">
								They defined your soundtrack this year with more plays than anyone else in your library.
							</p>
							<div class="inline-flex items-baseline gap-2 rounded-2xl border border-white/12 bg-white/[0.05] px-6 py-4">
								<span class="text-4xl font-extrabold tabular-nums" style="color: var(--rw-accent);">
									{summary.topArtist?.playCount.toLocaleString() ?? 0}
								</span>
								<span class="text-sm text-white/60">plays</span>
							</div>
						</div>
					</div>
				{:else if current === 2}
					<!-- Slide 3: Top Track -->
					<div class="grid flex-1 grid-cols-1 items-center gap-8 rounded-3xl border border-white/12 bg-white/[0.05] p-8 shadow-2xl backdrop-blur-2xl md:grid-cols-[320px_1fr]">
						<div class="relative aspect-square overflow-hidden rounded-3xl border border-white/15 bg-white/[0.06] shadow-2xl">
							{#if summary.topTrack?.image}
								<img src={summary.topTrack.image} alt={summary.topTrack.title} class="h-full w-full object-cover" />
							{:else}
								<div class="flex h-full w-full items-center justify-center">
									<HugeiconsIcon icon={MusicNote01Icon} class="h-24 w-24 text-white/50" />
								</div>
							{/if}
						</div>
						<div class="space-y-4">
							<div class="text-xs font-semibold uppercase tracking-[0.14em] text-white/55">Your #1 Track</div>
							<h2 class="text-4xl font-extrabold tracking-tight text-white sm:text-5xl">
								{summary.topTrack?.title ?? '—'}
							</h2>
							<p class="text-lg text-white/65">{summary.topTrack?.artist ?? ''}</p>
							<div class="flex flex-wrap items-center gap-3 pt-2">
								<div class="rounded-full border border-white/12 bg-white/[0.05] px-4 py-2 text-sm font-semibold text-white">
									{summary.topTrack?.playCount.toLocaleString() ?? 0} plays
								</div>
								{#if summary.topTrack?.song}
									<button
										type="button"
										onclick={() => quickPlay(summary.topTrack?.song ?? null)}
										class="inline-flex cursor-pointer items-center gap-2 rounded-full bg-white px-5 py-2 text-sm font-semibold text-black transition-opacity hover:opacity-90"
									>
										<HugeiconsIcon icon={PlayIcon} class="h-4 w-4 fill-current" />
										<span>Play Track</span>
									</button>
								{/if}
							</div>
						</div>
					</div>
				{:else if current === 3}
					<!-- Slide 4: Listening Profile -->
					<div class="grid flex-1 grid-cols-1 gap-4 md:grid-cols-2">
						<div class="rounded-3xl border border-white/12 bg-white/[0.05] p-6 backdrop-blur-2xl">
							<div class="text-xs font-semibold uppercase tracking-[0.14em] text-white/55">Top 5 Artists</div>
							<div class="mt-4 space-y-2.5">
								{#each summary.topArtists as artist, i (artist.name + i)}
									<div class="flex items-center justify-between rounded-xl border border-white/8 bg-white/[0.03] px-3.5 py-2.5">
										<div class="flex items-center gap-3 min-w-0">
											<span class="w-5 text-xs font-bold tabular-nums" style="color: var(--rw-accent);">{i + 1}</span>
											<span class="truncate text-sm font-semibold text-white">{artist.name}</span>
										</div>
										<span class="text-xs text-white/55 tabular-nums">{artist.playCount} plays</span>
									</div>
								{/each}
							</div>
						</div>

						<div class="rounded-3xl border border-white/12 bg-white/[0.05] p-6 backdrop-blur-2xl">
							<div class="text-xs font-semibold uppercase tracking-[0.14em] text-white/55">Top 5 Tracks</div>
							<div class="mt-4 space-y-2">
								{#each summary.topTracks as track, i (track.title + i)}
									<div class="flex items-center justify-between gap-2 rounded-xl border border-white/8 bg-white/[0.03] px-3 py-2">
										<div class="flex items-center gap-3 min-w-0">
											<span class="w-4 text-xs font-bold tabular-nums" style="color: var(--rw-accent);">{i + 1}</span>
											{#if track.image}
												<img src={track.image} alt={track.title} class="h-8 w-8 rounded-md object-cover shrink-0" />
											{/if}
											<div class="min-w-0">
												<div class="truncate text-sm font-semibold text-white">{track.title}</div>
												<div class="truncate text-xs text-white/55">{track.artist}</div>
											</div>
										</div>
										<span class="shrink-0 text-xs text-white/55 tabular-nums">{track.playCount}</span>
									</div>
								{/each}
							</div>
						</div>

						<div class="rounded-3xl border border-white/12 bg-white/[0.05] p-6 backdrop-blur-2xl md:col-span-2">
							<div class="flex flex-wrap items-center justify-between gap-2">
								<div>
									<div class="text-xs font-semibold uppercase tracking-[0.14em] text-white/55">Clock Profile</div>
									<h3 class="mt-1 text-xl font-bold text-white">
										Peak time: <span style="color: var(--rw-accent);">{summary.peakLabel}</span>
										{#if summary.peakHour !== null}
											<span class="text-white/60">({formatHour(summary.peakHour)})</span>
										{/if}
									</h3>
								</div>
							</div>
							{#if summary.hourlyPlays.length === 24}
								<div class="mt-5 flex h-28 items-end gap-1">
									{#each summary.hourlyPlays as count, h (h)}
										<div
											class="flex-1 rounded-t-sm transition-all"
											title="{formatHour(h)}: {count} plays"
											style="height: {Math.max(8, Math.round((count / maxHour) * 100))}%; background: {h === summary.peakHour ? theme.accent : 'rgba(255,255,255,0.18)'};"
										></div>
									{/each}
								</div>
								<div class="mt-2 flex justify-between text-[11px] text-white/45">
									<span>12 AM</span><span>6 AM</span><span>12 PM</span><span>6 PM</span><span>11 PM</span>
								</div>
							{/if}
						</div>
					</div>
				{:else}
					<!-- Slide 5: Share Card -->
					<div class="flex flex-1 flex-col items-center justify-center gap-8 rounded-3xl border border-white/12 bg-white/[0.05] p-8 backdrop-blur-2xl md:flex-row">
						<div
							class="flex w-full max-w-[340px] flex-col gap-5 rounded-3xl border border-white/20 p-7 shadow-2xl"
							style="background: radial-gradient(90% 60% at 15% 15%, var(--rw-glow-a), transparent 70%), radial-gradient(80% 60% at 90% 90%, var(--rw-glow-b), transparent 70%), #0c0c10;"
						>
							<div class="flex items-center justify-between">
								<span class="rounded-full border border-white/15 bg-white/5 px-2.5 py-0.5 text-[10px] font-bold uppercase tracking-widest text-white">Nocturne Rewind</span>
								<span class="text-xs font-semibold text-white/60">{YEAR}</span>
							</div>
							<div>
								<div class="text-[10px] font-semibold uppercase tracking-widest text-white/55">Total Listening</div>
								<div class="mt-1 text-5xl font-extrabold tracking-tight text-white tabular-nums">{summary.durationLabel}</div>
							</div>
							<div class="grid grid-cols-2 gap-3 text-sm">
								<div>
									<div class="text-[10px] uppercase tracking-wider text-white/50">Top Artist</div>
									<div class="truncate font-semibold text-white">{summary.topArtist?.name ?? '—'}</div>
								</div>
								<div>
									<div class="text-[10px] uppercase tracking-wider text-white/50">Top Track</div>
									<div class="truncate font-semibold text-white">{summary.topTrack?.title ?? '—'}</div>
								</div>
								<div>
									<div class="text-[10px] uppercase tracking-wider text-white/50">Plays</div>
									<div class="font-semibold text-white tabular-nums">{summary.totalPlays.toLocaleString()}</div>
								</div>
								<div>
									<div class="text-[10px] uppercase tracking-wider text-white/50">Peak</div>
									<div class="truncate font-semibold text-white">{summary.peakLabel}</div>
								</div>
							</div>
						</div>

						<div class="max-w-sm space-y-4">
							<div class="text-xs font-semibold uppercase tracking-[0.14em] text-white/55">Export</div>
							<h2 class="text-3xl font-bold tracking-tight text-white">Save your {YEAR} card.</h2>
							<p class="text-sm leading-relaxed text-white/60">
								Pick a glow tint and download a high-resolution PNG story card straight from Nocturne.
							</p>
							<div class="flex items-center gap-2.5 pt-1">
								{#each THEMES as t, i (t.id)}
									<button
										type="button"
										aria-label="Theme {t.label}"
										onclick={() => (themeIdx = i)}
										class="h-7 w-7 cursor-pointer rounded-full border-2 transition-transform hover:scale-110 {themeIdx === i ? 'border-white scale-110' : 'border-transparent'}"
										style="background: {t.color};"
									></button>
								{/each}
							</div>
							<div class="pt-2">
								<button
									type="button"
									disabled={exporting}
									onclick={downloadCardPng}
									class="inline-flex cursor-pointer items-center gap-2 rounded-full bg-white px-5 py-2.5 text-sm font-semibold text-black transition-opacity hover:opacity-90 disabled:opacity-60"
								>
									<HugeiconsIcon icon={Download04Icon} class="h-4 w-4" />
									<span>{exporting ? 'Generating PNG…' : 'Save Story Card (PNG)'}</span>
								</button>
							</div>
						</div>
					</div>
				{/if}
			</div>
		{/if}

		<!-- Bottom footer navigation -->
		{#if hasData && !loading}
			<footer class="flex items-center justify-between">
				<div class="flex items-center gap-2">
					<button
						type="button"
						disabled={current === 0}
						onclick={prev}
						class="inline-flex cursor-pointer items-center gap-1 rounded-full border border-white/12 bg-white/5 px-3.5 py-1.5 text-xs font-medium text-white backdrop-blur-md transition-colors hover:bg-white/12 disabled:opacity-35"
					>
						<HugeiconsIcon icon={ArrowLeft01Icon} class="h-3.5 w-3.5" />
						<span>Prev</span>
					</button>
					<button
						type="button"
						disabled={current === SLIDE_COUNT - 1}
						onclick={next}
						class="inline-flex cursor-pointer items-center gap-1 rounded-full border border-white/12 bg-white/5 px-3.5 py-1.5 text-xs font-medium text-white backdrop-blur-md transition-colors hover:bg-white/12 disabled:opacity-35"
					>
						<span>Next</span>
						<HugeiconsIcon icon={ArrowRight01Icon} class="h-3.5 w-3.5" />
					</button>
					<span class="ml-2 text-xs text-white/50 tabular-nums">{current + 1} / {SLIDE_COUNT}</span>
				</div>
				<span class="text-xs text-white/45">Arrow keys · Space pause · Esc close</span>
			</footer>
		{/if}
	</div>
</div>
