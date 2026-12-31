<script lang="ts">
	import { fade, fly } from 'svelte/transition';
	import { cubicOut } from 'svelte/easing';
	import { HugeiconsIcon } from '@hugeicons/svelte';
	import {
		Cancel01Icon,
		FavouriteIcon,
		PlayIcon,
		PauseIcon,
		PreviousIcon,
		NextIcon,
		ShuffleIcon,
		RepeatIcon,
		RepeatOne01Icon,
		MusicNote01Icon,
		Add01Icon,
		Mic01Icon,
		Queue01Icon,
		VolumeHighIcon,
		VolumeMute02Icon,
		Comment01Icon
	} from '@hugeicons/core-free-icons';
	import * as api from '$lib/api';
	import type { SongItem } from '$lib/api';
	import { isSongAi } from '$lib/aifilter.svelte';
	import AiBadge from './AiBadge.svelte';
	import {
		playback,
		prefs,
		np,
		toggleNowPlayingLike,
		openAddToPlaylist,
		wheelVolume,
		nudgeVolume,
		dragVolume,
		commitVolume,
		toggleMute,
		handleTogglePause,
		handleSeek,
		handleNextTrack,
		handlePrevTrack
	} from '$lib/player.svelte';
	import { thumb } from '$lib/thumb';
	import { getSongMotionArtwork } from '$lib/canvas';
	import ExplicitIcon from './ExplicitIcon.svelte';
	import ArtistLine from './ArtistLine.svelte';
	import { Button } from '$lib/components/ui/button';
	import AnimatedArtwork from './AnimatedArtwork.svelte';
	import WaveformSeekbar from './WaveformSeekbar.svelte';
	import AudioQualityBadge from './AudioQualityBadge.svelte';
	import { appearance } from '$lib/theme.svelte';
	import LyricsView from './LyricsView.svelte';
	import QueueList from './QueueList.svelte';
	import CommentsView from './CommentsView.svelte';
	import TrackMenu from './TrackMenu.svelte';

	let activeTab = $state<'lyrics' | 'queue' | 'comments'>('lyrics');
	// Default to false for proper fullscreen theater view
	let userShowPanel = $state(false);
	let volDragging = $state(false);

	const isSpotifyLayout = $derived(prefs.fullscreenLayout === 'spotify');

	// Shared portrait layout persists across both Nocturne and Spotify fullscreen themes.
	let isPortrait = $state(
		typeof window !== 'undefined' && window.matchMedia('(orientation: portrait)').matches
	);

	$effect(() => {
		const mq = window.matchMedia('(orientation: portrait)');
		isPortrait = mq.matches;
		const onChange = (e: MediaQueryListEvent) => (isPortrait = e.matches);
		mq.addEventListener('change', onChange);
		return () => mq.removeEventListener('change', onChange);
	});

	// Unified 3s AFK/idle auto-hide for both Nocturne & Spotify layouts.
	let controlsVisible = $state(true);
	let mouseTimer: ReturnType<typeof setTimeout> | null = null;

	let lastX = NaN;
	let lastY = NaN;
	function onPointerMove(e: MouseEvent) {
		if (e.screenX === lastX && e.screenY === lastY) return;
		lastX = e.screenX;
		lastY = e.screenY;
		onUserActivity();
	}

	function scheduleHide() {
		if (mouseTimer) clearTimeout(mouseTimer);
		mouseTimer = setTimeout(() => {
			if (!volDragging && seekDrag === null) {
				controlsVisible = false;
			}
		}, 3000);
	}

	function onUserActivity() {
		controlsVisible = true;
		scheduleHide();
	}

	$effect(() => {
		void isSpotifyLayout;
		void userShowPanel;
		scheduleHide();
		return () => {
			if (mouseTimer) clearTimeout(mouseTimer);
		};
	});

	function durationSecs(d?: string): number | undefined {
		if (!d) return undefined;
		const parts = d.split(':').map(Number);
		if (!parts.length || parts.some(Number.isNaN)) return undefined;
		return parts.reduce((a, b) => a * 60 + b, 0);
	}

	const fmt = (secs: number) => {
		if (!secs || secs < 0) return '0:00';
		const t = Math.floor(secs);
		const h = Math.floor(t / 3600);
		const m = Math.floor((t % 3600) / 60);
		const s = t % 60;
		const mm = h ? m.toString().padStart(2, '0') : `${m}`;
		return `${h ? `${h}:` : ''}${mm}:${s.toString().padStart(2, '0')}`;
	};

	// --- Transport Controls ---
	let seekDrag = $state<number | null>(null);
	const currentPos = $derived(seekDrag ?? playback.position);
	const durationNum = $derived(durationSecs(playback.now?.duration) ?? playback.duration);
	const progressPct = $derived(
		durationNum > 0 ? Math.min(100, Math.max(0, (currentPos / durationNum) * 100)) : 0
	);
	const repeat = $derived(playback.queue.repeat ?? 'off');

	// --- Queue Items & Up Next Preview (Limusic v1.3.0) ---
	const currentSong = $derived.by(() => {
		const cur = playback.queue.items[playback.queue.currentIndex];
		return cur?.video_id === playback.now?.videoId ? cur : null;
	});

	const nextSong = $derived.by<SongItem | null>(() => {
		const items = playback.queue.items;
		const nextIndex = playback.queue.currentIndex + 1;
		if (nextIndex >= 0 && nextIndex < items.length) {
			return items[nextIndex];
		}
		return null;
	});

	const remainingSecs = $derived(Math.max(0, durationNum - currentPos));
	const showUpNext = $derived(
		!userShowPanel &&
		remainingSecs > 0 &&
		remainingSecs <= 22 &&
		nextSong !== null &&
		!playback.paused
	);

	// --- Animated Album Art (Canvases / Motion Video) ---
	let canvasUrl = $state<string | null>(null);
	let canvasReady = $state(false);
	let canvasVideoEl = $state<HTMLVideoElement | null>(null);
	let theaterCanvasVideoEl = $state<HTMLVideoElement | null>(null);
	let ambientCanvasVideoEl = $state<HTMLVideoElement | null>(null);

	$effect(() => {
		const now = playback.now;
		canvasUrl = null;
		canvasReady = false;
		if (!now || !prefs.animatedAlbumArt) return;

		let cancelled = false;
		const curSong = currentSong;
		getSongMotionArtwork(now.title, now.artists, curSong?.album ?? undefined)
			.then((u) => {
				if (!cancelled && u) {
					canvasUrl = u;
				}
			})
			.catch(() => {});

		return () => {
			cancelled = true;
		};
	});

	$effect(() => {
		if (canvasVideoEl) {
			if (playback.paused) {
				canvasVideoEl.pause();
			} else if (canvasUrl) {
				canvasVideoEl.play().catch(() => {});
			}
		}
		if (theaterCanvasVideoEl) {
			if (playback.paused) {
				theaterCanvasVideoEl.pause();
			} else if (canvasUrl) {
				theaterCanvasVideoEl.play().catch(() => {});
			}
		}
		if (ambientCanvasVideoEl) {
			if (playback.paused) {
				ambientCanvasVideoEl.pause();
			} else if (canvasUrl) {
				ambientCanvasVideoEl.play().catch(() => {});
			}
		}
	});

	function onSeekInput(e: Event) {
		seekDrag = Number((e.target as HTMLInputElement).value);
	}

	function onSeekCommit(e: Event) {
		const v = Number((e.target as HTMLInputElement).value);
		seekDrag = null;
		handleSeek(v);
	}

	function cycleRepeat() {
		const order: api.RepeatMode[] = ['off', 'all', 'one'];
		const next = order[(order.indexOf(repeat) + 1) % order.length];
		api.setRepeat(next);
	}

	function onKey(e: KeyboardEvent) {
		if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return;
		const key = e.key.toLowerCase();
		if (key === 'l' || key === 'q' || key === 'c') {
			e.preventDefault();
			const tab = key === 'l' ? 'lyrics' : key === 'q' ? 'queue' : 'comments';
			if (userShowPanel && activeTab === tab) {
				userShowPanel = false;
			} else {
				activeTab = tab;
				userShowPanel = true;
			}
			return;
		}
		onUserActivity();
		if (e.key === 'Escape' || key === 'f' || e.key === 'F11') {
			e.preventDefault();
			np.fullscreenOpen = false;
		} else if (e.key === ' ' || e.code === 'Space') {
			e.preventDefault();
			handleTogglePause();
		} else if (e.key === 'ArrowRight') {
			e.preventDefault();
			handleSeek(Math.min(durationNum, playback.position + 5));
		} else if (e.key === 'ArrowLeft') {
			e.preventDefault();
			handleSeek(Math.max(0, playback.position - 5));
		} else if (e.key === 'ArrowUp') {
			e.preventDefault();
			nudgeVolume(5);
		} else if (e.key === 'ArrowDown') {
			e.preventDefault();
			nudgeVolume(-5);
		}
	}

	let justLiked = $state(false);
	function toggleLike() {
		justLiked = playback.rating !== 'like';
		toggleNowPlayingLike();
	}

	let ambientCanvasReady = $state(false);
	let ambientCanvasError = $state(false);
	let coverAttempt = $state(0);
	$effect(() => {
		playback.now?.thumbnail;
		coverAttempt = 0;
		ambientCanvasReady = false;
		ambientCanvasError = false;
	});
	$effect(() => {
		canvasUrl;
		ambientCanvasReady = false;
		ambientCanvasError = false;
	});
	const coverSrcs = $derived([720, 400, 120].map((px) => thumb(playback.now?.thumbnail, px)));
	const coverSrc = $derived(coverSrcs[coverAttempt] ?? thumb(playback.now?.thumbnail, 400));
</script>

<svelte:window onkeydown={onKey} onmousemove={onPointerMove} onpointerdown={onUserActivity} />

<!-- Fullscreen Root Container: Covers whole screen at z-[90] -->
<div
	class="fixed inset-0 z-[90] flex flex-col select-none overflow-hidden bg-background text-foreground animate-in fade-in-0 duration-300 {!controlsVisible ? 'cursor-none [&_*]:cursor-none' : ''}"
	tabindex="-1"
>
	<!-- Dynamic Background: Kawarp WebGL mesh (with internal img fallback) or static blurred cover -->
	{#if coverSrc}
		{#if prefs.animatedArtwork}
			<AnimatedArtwork
				src={thumb(playback.now?.thumbnail, 256) ?? coverSrc}
				class="pointer-events-none absolute inset-0 h-full w-full scale-115 object-cover"
				style="opacity: {Math.min(1, Math.max(0.55, appearance.fullscreenLightness * 1.35))}; filter: saturate({Math.round(Math.max(1.25, appearance.fullscreenSaturation) * 100)}%) contrast(1.12);"
				intensity={appearance.fullscreenWarp}
				speed={appearance.fullscreenSpeed}
				blur={appearance.fullscreenBlur}
			/>
		{:else}
			<img
				src={coverSrc}
				alt=""
				onerror={() => {
					if (coverAttempt < coverSrcs.length - 1) coverAttempt += 1;
				}}
				class="pointer-events-none absolute inset-0 h-full w-full scale-115 object-cover"
				style="opacity: {Math.min(1, Math.max(0.5, appearance.fullscreenLightness * 1.25))}; filter: blur({appearance.fullscreenBlur}px) saturate({Math.round(Math.max(1.25, appearance.fullscreenSaturation) * 100)}%) contrast(1.12);"
			/>
		{/if}
	{/if}
	{#if prefs.animatedAlbumArt && canvasUrl && !ambientCanvasError}
		<!-- svelte-ignore a11y_media_has_caption -->
		<video
			bind:this={ambientCanvasVideoEl}
			src={canvasUrl}
			autoplay
			loop
			muted
			playsinline
			onloadeddata={() => (ambientCanvasReady = true)}
			oncanplay={() => (ambientCanvasReady = true)}
			onerror={() => (ambientCanvasError = true)}
			class="pointer-events-none absolute inset-0 h-full w-full scale-115 object-cover transition-opacity duration-500"
			style="opacity: {ambientCanvasReady ? Math.min(1, Math.max(0.55, appearance.fullscreenLightness * 1.3)) : 0}; filter: blur({Math.round(appearance.fullscreenBlur * 0.5)}px) saturate({Math.round(Math.max(1.25, appearance.fullscreenSaturation) * 100)}%) contrast(1.12);"
		></video>
	{/if}
	<!-- Soft dark edge vignette for crisp lyrics contrast without desaturating the center -->
	<div
		class="pointer-events-none absolute inset-0"
		style="background: radial-gradient(ellipse at center, rgba(0,0,0,0.12) 0%, rgba(0,0,0,0.48) 100%);"
	></div>

	<!-- Ambient User Theme Tint (Subtle glow matching active primary accent) -->
	<div
		class="pointer-events-none absolute inset-0 opacity-20 transition-opacity duration-500"
		style="background: radial-gradient(120% 120% at 50% 15%, color-mix(in srgb, var(--primary) 45%, transparent) 0%, transparent 65%), radial-gradient(90% 90% at 85% 85%, color-mix(in srgb, var(--primary) 25%, transparent) 0%, transparent 70%);"
	></div>

	<!-- Top Header Bar (Nocturne layout only; Spotify layout uses its own slide-up dock with zero redundancy) -->
	{#if !isSpotifyLayout}
		<header
			class="relative z-20 flex shrink-0 items-center justify-between px-6 sm:px-10 xl:px-14 transition-all duration-300 ease-out {!controlsVisible
				? 'max-h-0 py-0 opacity-0 -translate-y-3 overflow-hidden pointer-events-none'
				: 'max-h-20 pt-4 pb-2 sm:pt-5 xl:pt-6 opacity-100 translate-y-0 pointer-events-auto'}"
		>
		<div class="flex items-center gap-3.5 min-w-0">
			<div class="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-foreground/10 text-foreground backdrop-blur-md shadow-sm border border-white/10">
				<HugeiconsIcon icon={MusicNote01Icon} class="h-4.5 w-4.5" />
			</div>
			<div class="truncate text-xs sm:text-sm font-semibold uppercase tracking-widest text-foreground/80 drop-shadow-sm">
				{playback.queue.sourceName || 'Nocturne Music'}
			</div>
		</div>

		<!-- Top Right Action Cluster (Lyrics / Queue Switcher + Exit) -->
		<div class="flex items-center gap-3 shrink-0">
			<!-- Translucent glass switcher between Lyrics and Queue -->
			<div class="flex items-center rounded-[calc(var(--radius,0.45rem)+4px)] border border-white/20 dark:border-white/10 bg-white/10 dark:bg-black/25 p-0.5 backdrop-blur-xl shadow-lg">
				<button
					type="button"
					onclick={() => {
						if (activeTab === 'lyrics' && userShowPanel) {
							userShowPanel = false;
						} else {
							activeTab = 'lyrics';
							userShowPanel = true;
						}
					}}
					aria-label="Toggle Lyrics (L)"
					class="flex items-center gap-1.5 rounded-[var(--radius,0.45rem)] px-3 py-1.5 text-xs font-medium transition-all duration-200 cursor-pointer {userShowPanel && activeTab === 'lyrics'
						? 'bg-white/25 dark:bg-white/15 text-foreground shadow-xs font-semibold'
						: 'text-foreground/70 hover:text-foreground hover:bg-white/10'}"
				>
					<HugeiconsIcon icon={Mic01Icon} class="h-3.5 w-3.5 {userShowPanel && activeTab === 'lyrics' ? 'text-primary' : ''}" />
					<span>Lyrics</span>
				</button>
				<button
					type="button"
					onclick={() => {
						if (activeTab === 'queue' && userShowPanel) {
							userShowPanel = false;
						} else {
							activeTab = 'queue';
							userShowPanel = true;
						}
					}}
					aria-label="Toggle Queue (Q)"
					class="flex items-center gap-1.5 rounded-[var(--radius,0.45rem)] px-3 py-1.5 text-xs font-medium transition-all duration-200 cursor-pointer {userShowPanel && activeTab === 'queue'
						? 'bg-white/25 dark:bg-white/15 text-foreground shadow-xs font-semibold'
						: 'text-foreground/70 hover:text-foreground hover:bg-white/10'}"
				>
					<HugeiconsIcon icon={Queue01Icon} class="h-3.5 w-3.5 {userShowPanel && activeTab === 'queue' ? 'text-primary' : ''}" />
					<span>Queue</span>
				</button>
				<button
					type="button"
					onclick={() => {
						if (activeTab === 'comments' && userShowPanel) {
							userShowPanel = false;
						} else {
							activeTab = 'comments';
							userShowPanel = true;
						}
					}}
					aria-label="Toggle Comments (C)"
					class="flex items-center gap-1.5 rounded-[var(--radius,0.45rem)] px-3 py-1.5 text-xs font-medium transition-all duration-200 cursor-pointer {userShowPanel && activeTab === 'comments'
						? 'bg-white/25 dark:bg-white/15 text-foreground shadow-xs font-semibold'
						: 'text-foreground/70 hover:text-foreground hover:bg-white/10'}"
				>
					<HugeiconsIcon icon={Comment01Icon} class="h-3.5 w-3.5 {userShowPanel && activeTab === 'comments' ? 'text-primary' : ''}" />
					<span>Comments</span>
				</button>
			</div>

			<Button
				variant="outline"
				size="sm"
				onclick={() => (np.fullscreenOpen = false)}
				aria-label="Exit Fullscreen (Esc)"
				class="gap-1.5 rounded-[var(--radius,0.45rem)] border-white/20 dark:border-white/10 bg-white/10 dark:bg-black/25 px-3.5 py-1.5 text-xs font-medium text-foreground backdrop-blur-xl transition-all duration-200 hover:bg-white/20 dark:hover:bg-black/40 hover:scale-[1.02] cursor-pointer shadow-lg"
			>
				<HugeiconsIcon icon={Cancel01Icon} class="h-3.5 w-3.5" />
				<span>Exit</span>
				<kbd class="ml-0.5 rounded bg-white/15 dark:bg-white/10 px-1 py-0.5 text-[10px] text-foreground/80 border border-white/10">Esc</kbd>
			</Button>
		</div>
	</header>
	{/if}

	<!-- Main Content Area -->
	<div class="relative z-10 flex min-h-0 flex-1 w-full overflow-hidden">
		{#if isPortrait}
			{@const portraitIdle = !userShowPanel && !controlsVisible}
			<!-- Shared portrait layout for both Nocturne and Spotify themes -->
			<main
				class="relative flex h-full w-full min-h-0 flex-col gap-4 px-5 pb-6 pt-3"
				onwheel={wheelVolume}
				ontouchstart={onUserActivity}
			>
				{#if userShowPanel}
					<!-- Panel open: compact art on left + title/artist to its right at top -->
					<div class="mx-auto flex w-full max-w-2xl shrink-0 flex-row items-center gap-4">
						<div
							role="button"
							tabindex="0"
							onclick={() => handleTogglePause()}
							onkeydown={(e) => (e.key === 'Enter' || e.key === ' ') && handleTogglePause()}
							class="group/art relative aspect-square w-24 shrink-0 cursor-pointer overflow-hidden rounded-2xl ring-1 ring-white/15 shadow-2xl sm:w-28"
							title={playback.paused ? 'Play' : 'Pause'}
						>
							{#if coverSrc}
								<img
									src={coverSrc}
									alt={playback.now?.title ?? 'Album Art'}
									class="h-full w-full object-cover transition duration-500 group-hover/art:scale-102"
									in:fade={{ duration: 250 }}
								/>
								{#if prefs.animatedAlbumArt && canvasUrl}
									<!-- svelte-ignore a11y_media_has_caption -->
									<video
										bind:this={canvasVideoEl}
										src={canvasUrl}
										autoplay
										loop
										muted
										playsinline
										onloadeddata={() => (canvasReady = true)}
										oncanplay={() => (canvasReady = true)}
										class="pointer-events-none absolute inset-0 h-full w-full object-cover transition-opacity duration-700 ease-out {canvasReady ? 'opacity-100' : 'opacity-0'}"
									></video>
								{/if}
							{:else}
								<div class="flex h-full w-full items-center justify-center bg-muted text-muted-foreground/40">
									<HugeiconsIcon icon={MusicNote01Icon} class="h-10 w-10" />
								</div>
							{/if}
						</div>

						<div class="min-w-0 flex-1">
							<div class="flex items-center gap-2 min-w-0">
								<h2 class="truncate font-heading text-xl font-bold tracking-tight text-foreground sm:text-2xl">
									{playback.now?.title ?? 'Nothing playing'}
								</h2>
								{#if playback.now}
									<AiBadge verdict={isSongAi({ artists: playback.now.artists ?? '', artist_runs: playback.now.artistRuns })} />
								{/if}
							</div>
							<div class="mt-1 flex items-center gap-1.5 truncate text-sm font-medium text-muted-foreground">
								{#if playback.now?.explicit}
									<ExplicitIcon class="h-3.5 w-3.5 shrink-0" />
								{/if}
								<span class="truncate">
									<ArtistLine
										runs={playback.now?.artistRuns}
										text={playback.now?.artists ?? ''}
										class="text-muted-foreground hover:text-foreground transition-colors"
									/>
								</span>
								{#if playback.now?.audioQuality}
									<AudioQualityBadge quality={playback.now?.audioQuality} size="sm" class="shrink-0" />
								{/if}
							</div>
						</div>

						{#if playback.now && !api.isLocalId(playback.now.videoId)}
							<div class="flex shrink-0 items-center gap-1">
								<Button
									variant="ghost"
									size="icon-sm"
									onclick={toggleLike}
									aria-label="Like track"
									class="hover:text-foreground cursor-pointer"
								>
									<span
										class="inline-flex"
										class:animate-heart-pop={justLiked}
										onanimationend={() => (justLiked = false)}
									>
										<HugeiconsIcon
											icon={FavouriteIcon}
											class="h-5 w-5 {playback.rating === 'like' ? 'fill-current text-primary' : 'text-muted-foreground'}"
										/>
									</span>
								</Button>
								{#if currentSong}
									<TrackMenu
										song={currentSong}
										onAdd={() => openAddToPlaylist(currentSong)}
										triggerClass="hover:text-foreground cursor-pointer"
									/>
								{/if}
							</div>
						{/if}
					</div>

					<!-- Middle: Lyrics / Queue / Comments panel -->
					<div class="mx-auto flex w-full max-w-2xl min-h-0 flex-1 flex-col overflow-hidden">
						{#if activeTab === 'lyrics'}
							<section class="relative flex h-full w-full min-h-0 flex-col overflow-hidden [mask-image:linear-gradient(to_bottom,transparent_0%,black_6%,black_94%,transparent_100%)]">
								<LyricsView expanded={true} />
							</section>
						{:else if activeTab === 'queue'}
							<section class="relative flex h-full w-full min-h-0 flex-col overflow-hidden rounded-2xl border border-white/15 bg-card/40 dark:bg-black/35 backdrop-blur-2xl shadow-2xl p-3">
								<QueueList />
							</section>
						{:else if activeTab === 'comments'}
							<section class="relative flex h-full w-full min-h-0 flex-col overflow-hidden rounded-2xl border border-white/15 bg-card/40 dark:bg-black/35 backdrop-blur-2xl shadow-2xl p-4">
								<CommentsView videoId={playback.now?.videoId} />
							</section>
						{/if}
					</div>
				{:else}
					<!-- No panel open: artwork always centered vertically & horizontally; title & artist bottom-left above player bar -->
					<div class="flex min-h-0 flex-1 flex-col items-center justify-center px-2">
						<div
							role="button"
							tabindex="0"
							onclick={() => handleTogglePause()}
							onkeydown={(e) => (e.key === 'Enter' || e.key === ' ') && handleTogglePause()}
							class="group/art relative aspect-square w-[min(78vw,48vh,28rem)] cursor-pointer overflow-hidden rounded-3xl ring-1 ring-white/15 shadow-[0_28px_80px_rgba(0,0,0,0.6)] transition-transform duration-500 ease-[cubic-bezier(0.22,1,0.36,1)] hover:scale-[1.01]"
							title={playback.paused ? 'Play' : 'Pause'}
						>
							{#if coverSrc}
								<img
									src={coverSrc}
									alt={playback.now?.title ?? 'Album Art'}
									class="h-full w-full object-cover"
									in:fade={{ duration: 250 }}
								/>
								{#if prefs.animatedAlbumArt && canvasUrl}
									<!-- svelte-ignore a11y_media_has_caption -->
									<video
										bind:this={canvasVideoEl}
										src={canvasUrl}
										autoplay
										loop
										muted
										playsinline
										onloadeddata={() => (canvasReady = true)}
										oncanplay={() => (canvasReady = true)}
										class="pointer-events-none absolute inset-0 h-full w-full object-cover transition-opacity duration-700 ease-out {canvasReady ? 'opacity-100' : 'opacity-0'}"
									></video>
								{/if}
							{:else}
								<div class="flex h-full w-full items-center justify-center bg-muted text-muted-foreground/40">
									<HugeiconsIcon icon={MusicNote01Icon} class="h-20 w-20" />
								</div>
							{/if}
						</div>
					</div>

					<div
						class="flex w-full shrink-0 items-center justify-between gap-3 px-1 transition-transform duration-500 ease-[cubic-bezier(0.22,1,0.36,1)] {portraitIdle
							? 'translate-y-24'
							: 'translate-y-0'}"
					>
						<div class="min-w-0 flex-1">
							<div class="flex items-center gap-2 min-w-0">
								<h2 class="truncate font-heading text-2xl font-extrabold tracking-tight text-white drop-shadow-[0_2px_12px_rgba(0,0,0,0.65)]">
									{playback.now?.title ?? 'Nothing playing'}
								</h2>
								{#if playback.now}
									<AiBadge verdict={isSongAi({ artists: playback.now.artists ?? '', artist_runs: playback.now.artistRuns })} />
								{/if}
							</div>
							<div class="mt-1 flex items-center gap-1.5 truncate text-sm font-medium text-white/80 drop-shadow-[0_1px_8px_rgba(0,0,0,0.6)]">
								{#if playback.now?.explicit}
									<ExplicitIcon class="h-3.5 w-3.5 shrink-0" />
								{/if}
								<span class="truncate">
									<ArtistLine
										runs={playback.now?.artistRuns}
										text={playback.now?.artists ?? ''}
										class="text-white/80 hover:text-white transition-colors"
									/>
								</span>
								{#if playback.now?.audioQuality}
									<AudioQualityBadge quality={playback.now?.audioQuality} size="sm" class="shrink-0" />
								{/if}
							</div>
						</div>

						{#if playback.now && !api.isLocalId(playback.now.videoId)}
							<div
								class="flex shrink-0 items-center gap-1 transition-opacity duration-300 {portraitIdle
									? 'opacity-0 pointer-events-none'
									: 'opacity-100 pointer-events-auto'}"
							>
								<Button
									variant="ghost"
									size="icon-sm"
									onclick={toggleLike}
									aria-label="Like track"
									class="text-white/80 hover:text-white cursor-pointer"
								>
									<span
										class="inline-flex"
										class:animate-heart-pop={justLiked}
										onanimationend={() => (justLiked = false)}
									>
										<HugeiconsIcon
											icon={FavouriteIcon}
											class="h-5 w-5 {playback.rating === 'like' ? 'fill-current text-primary' : 'text-white/80'}"
										/>
									</span>
								</Button>
								{#if currentSong}
									<TrackMenu
										song={currentSong}
										onAdd={() => openAddToPlaylist(currentSong)}
										triggerClass="text-white/80 hover:text-white cursor-pointer"
									/>
								{/if}
							</div>
						{/if}
					</div>
				{/if}

				<!-- Bottom: Full-width scrubber & playback controls -->
				<div
					class="w-full shrink-0 space-y-3 pt-2 transition-all duration-500 ease-[cubic-bezier(0.22,1,0.36,1)] {portraitIdle
						? 'opacity-0 translate-y-4 pointer-events-none'
						: 'opacity-100 translate-y-0'}"
				>
					<div class="w-full">
						{#if prefs.waveformSeekbar}
							<WaveformSeekbar
								position={currentPos}
								duration={durationNum || 0}
								height={24}
								barCount={64}
								onSeek={(v) => (seekDrag = v)}
								onCommit={(v) => {
									seekDrag = null;
									handleSeek(v);
								}}
							/>
						{:else}
							<input
								type="range"
								class="range theater-range w-full cursor-pointer"
								style="--pct:{progressPct}%"
								min="0"
								max={durationNum || 0}
								value={currentPos}
								oninput={onSeekInput}
								onchange={onSeekCommit}
								aria-label="Seek position"
							/>
						{/if}
						<div class="mt-1.5 flex justify-between text-xs font-medium tabular-nums text-muted-foreground">
							<span>{fmt(currentPos)}</span>
							<span>{playback.now?.duration ?? fmt(durationNum)}</span>
						</div>
					</div>

					<div class="flex items-center justify-center gap-4">
						<Button
							variant="ghost"
							size="icon-sm"
							onclick={() => api.toggleShuffle()}
							class="relative text-muted-foreground hover:text-foreground cursor-pointer"
							aria-label="Shuffle"
						>
							<HugeiconsIcon icon={ShuffleIcon} class="h-4 w-4 {playback.queue.shuffle ? 'text-primary' : ''}" />
							{#if playback.queue.shuffle}
								<span class="absolute bottom-0.5 left-1/2 -translate-x-1/2 size-1 rounded-full bg-primary pointer-events-none"></span>
							{/if}
						</Button>
						<Button
							variant="ghost"
							size="icon"
							onclick={() => handlePrevTrack()}
							class="text-foreground hover:text-primary cursor-pointer"
							aria-label="Previous track"
						>
							<HugeiconsIcon icon={PreviousIcon} class="h-6 w-6" />
						</Button>
						<button
							type="button"
							onclick={() => handleTogglePause()}
							class="flex h-13 w-13 items-center justify-center rounded-full shadow-lg transition hover:scale-105 active:scale-95 cursor-pointer {isSpotifyLayout ? 'bg-white text-black' : 'bg-primary text-primary-foreground shadow-primary/25'}"
							aria-label={playback.paused ? 'Play' : 'Pause'}
						>
							<HugeiconsIcon
								icon={PauseIcon}
								altIcon={PlayIcon}
								showAlt={playback.paused}
								class="h-6 w-6 fill-current"
							/>
						</button>
						<Button
							variant="ghost"
							size="icon"
							onclick={() => handleNextTrack()}
							class="text-foreground hover:text-primary cursor-pointer"
							aria-label="Next track"
						>
							<HugeiconsIcon icon={NextIcon} class="h-6 w-6" />
						</Button>
						<Button
							variant="ghost"
							size="icon-sm"
							onclick={cycleRepeat}
							class="relative text-muted-foreground hover:text-foreground cursor-pointer"
							aria-label="Repeat: {repeat}"
						>
							<HugeiconsIcon
								icon={RepeatIcon}
								altIcon={RepeatOne01Icon}
								showAlt={repeat === 'one'}
								class="h-4 w-4 {repeat !== 'off' ? 'text-primary' : ''}"
							/>
							{#if repeat !== 'off'}
								<span class="absolute bottom-0.5 left-1/2 -translate-x-1/2 size-1 rounded-full bg-primary pointer-events-none"></span>
							{/if}
						</Button>
					</div>

					<div class="flex items-center justify-between gap-2">
						<div class="flex items-center gap-1">
							<button
								type="button"
								onclick={() => {
									if (userShowPanel && activeTab === 'lyrics') userShowPanel = false;
									else { activeTab = 'lyrics'; userShowPanel = true; }
								}}
								class="flex h-9 w-9 cursor-pointer items-center justify-center rounded-full transition-colors hover:bg-white/10 hover:text-white {userShowPanel && activeTab === 'lyrics' ? 'text-primary' : 'text-muted-foreground'}"
								aria-label="Lyrics"
								title="Lyrics (L)"
							>
								<HugeiconsIcon icon={Mic01Icon} class="h-4.5 w-4.5" />
							</button>
							<button
								type="button"
								onclick={() => {
									if (userShowPanel && activeTab === 'queue') userShowPanel = false;
									else { activeTab = 'queue'; userShowPanel = true; }
								}}
								class="flex h-9 w-9 cursor-pointer items-center justify-center rounded-full transition-colors hover:bg-white/10 hover:text-white {userShowPanel && activeTab === 'queue' ? 'text-primary' : 'text-muted-foreground'}"
								aria-label="Queue"
								title="Queue (Q)"
							>
								<HugeiconsIcon icon={Queue01Icon} class="h-4.5 w-4.5" />
							</button>
							<button
								type="button"
								onclick={() => {
									if (userShowPanel && activeTab === 'comments') userShowPanel = false;
									else { activeTab = 'comments'; userShowPanel = true; }
								}}
								class="flex h-9 w-9 cursor-pointer items-center justify-center rounded-full transition-colors hover:bg-white/10 hover:text-white {userShowPanel && activeTab === 'comments' ? 'text-primary' : 'text-muted-foreground'}"
								aria-label="Comments"
								title="Comments (C)"
							>
								<HugeiconsIcon icon={Comment01Icon} class="h-4.5 w-4.5" />
							</button>
						</div>

						<div class="flex items-center gap-2">
							<button
								type="button"
								onclick={toggleMute}
								class="flex h-8 w-8 cursor-pointer items-center justify-center rounded-full text-muted-foreground transition-colors hover:bg-white/10 hover:text-foreground"
								aria-label={playback.volume === 0 ? 'Unmute' : 'Mute'}
							>
								<HugeiconsIcon
									icon={VolumeHighIcon}
									altIcon={VolumeMute02Icon}
									showAlt={playback.volume === 0}
									class="h-4 w-4"
								/>
							</button>
							<input
								type="range"
								class="range w-24 cursor-pointer"
								style="--pct:{playback.volume}%"
								min="0"
								max="100"
								value={playback.volume}
								onpointerdown={() => (volDragging = true)}
								oninput={(e) => dragVolume(Number(e.currentTarget.value))}
								onchange={(e) => commitVolume(Number(e.currentTarget.value))}
								aria-label="Volume"
							/>
							<button
								type="button"
								onclick={() => (np.fullscreenOpen = false)}
								class="ml-1 flex h-9 w-9 cursor-pointer items-center justify-center rounded-full text-muted-foreground transition-colors hover:bg-white/10 hover:text-foreground"
								aria-label="Exit Fullscreen (Esc)"
								title="Exit Fullscreen (Esc)"
							>
								<HugeiconsIcon icon={Cancel01Icon} class="h-4.5 w-4.5" />
							</button>
						</div>
					</div>
				</div>
			</main>
		{:else if isSpotifyLayout}
			<!-- Spotify Fullscreen Layout: Completely separate from Nocturne; smooth album art glide + right-side slide-in lyrics -->
			<main
				class="relative flex h-full w-full min-h-0 items-center justify-center px-8 pb-6 pt-4 sm:px-14"
				onwheel={wheelVolume}
			>
				<div
					class="flex h-full w-full max-w-[100rem] min-h-0 items-center justify-center transition-[gap] duration-500 ease-[cubic-bezier(0.22,1,0.36,1)] {userShowPanel
						? 'gap-10 xl:gap-16 portrait:flex-col portrait:gap-5 portrait:pb-24'
						: 'gap-0'}"
				>
					<div
						class="flex shrink-0 items-center justify-center transition-[width,transform] duration-500 ease-[cubic-bezier(0.22,1,0.36,1)] {userShowPanel
							? 'w-[min(34vw,24rem)] portrait:w-[min(56vw,28vh,16rem)]'
							: 'w-[min(46vw,54vh,30rem)]'}"
					>
						<div
							role="button"
							tabindex="0"
							onclick={() => handleTogglePause()}
							onkeydown={(e) => (e.key === 'Enter' || e.key === ' ') && handleTogglePause()}
							class="group/art relative aspect-square w-full overflow-hidden rounded-2xl ring-1 ring-white/15 shadow-[0_24px_80px_rgba(0,0,0,0.55)] transition-transform duration-500 ease-[cubic-bezier(0.22,1,0.36,1)] hover:scale-[1.01] cursor-pointer"
							title={playback.paused ? 'Play' : 'Pause'}
						>
							{#if coverSrc}
								<img
									src={coverSrc}
									alt={playback.now?.title ?? 'Album Art'}
									class="h-full w-full object-cover transition duration-500 group-hover/art:scale-102"
									in:fade={{ duration: 250 }}
								/>
								{#if prefs.animatedAlbumArt && canvasUrl}
									<!-- svelte-ignore a11y_media_has_caption -->
									<video
										bind:this={theaterCanvasVideoEl}
										src={canvasUrl}
										autoplay
										loop
										muted
										playsinline
										onloadeddata={() => (canvasReady = true)}
										oncanplay={() => (canvasReady = true)}
										class="pointer-events-none absolute inset-0 h-full w-full object-cover transition-opacity duration-700 ease-out {canvasReady ? 'opacity-100' : 'opacity-0'} group-hover/art:scale-102"
									></video>
								{/if}
							{:else}
								<div class="flex h-full w-full items-center justify-center bg-muted text-muted-foreground/40">
									<HugeiconsIcon icon={MusicNote01Icon} class="h-28 w-28" />
								</div>
							{/if}
						</div>
					</div>

					<!-- Right-side Lyrics / Queue / Comments slot: smoothly expands/slides from right so artwork glides both ways -->
					<div
						class="relative flex min-h-0 h-[82vh] flex-col overflow-hidden transition-[flex-basis,flex-grow,max-width,opacity,transform] duration-500 ease-[cubic-bezier(0.22,1,0.36,1)] {userShowPanel
							? 'flex-[1_1_0%] max-w-[54rem] opacity-100 translate-x-0 pointer-events-auto portrait:h-auto portrait:w-full portrait:max-w-2xl portrait:translate-y-0'
							: 'flex-[0_0_0%] max-w-0 opacity-0 translate-x-12 pointer-events-none portrait:h-0 portrait:w-full portrait:max-w-2xl portrait:translate-x-0 portrait:translate-y-6'}"
						aria-hidden={!userShowPanel}
					>
						{#if userShowPanel}
							<section
								class="relative flex h-full w-full min-h-0 flex-col overflow-hidden {activeTab === 'lyrics'
									? '[mask-image:linear-gradient(to_bottom,transparent_0%,black_6%,black_94%,transparent_100%)]'
									: 'rounded-2xl border border-white/15 bg-card/40 dark:bg-black/35 backdrop-blur-2xl shadow-2xl p-3'}"
							>
								{#if activeTab === 'lyrics'}
									<LyricsView expanded={true} />
								{:else if activeTab === 'queue'}
									<QueueList />
								{:else if activeTab === 'comments'}
									<CommentsView videoId={playback.now?.videoId} />
								{/if}
							</section>
						{/if}
					</div>
				</div>

				<!-- Bottom-left track metadata + Like & 3-dot Menu (always visible even after 3s idle) -->
				<div
					class="pointer-events-none fixed bottom-8 left-10 right-10 sm:left-14 sm:right-14 z-20 flex items-center gap-3 max-w-xl transition-transform duration-300 ease-out {controlsVisible ? '-translate-y-28 sm:-translate-y-32' : 'translate-y-0'}"
				>
					<div class="min-w-0 flex-1">
						<div class="flex items-center gap-2 min-w-0">
							<h2 class="truncate font-heading text-xl sm:text-2xl font-bold tracking-tight text-white drop-shadow-[0_2px_10px_rgba(0,0,0,0.5)]">
								{playback.now?.title ?? 'Nothing playing'}
							</h2>
							{#if playback.now}
								<AiBadge verdict={isSongAi({ artists: playback.now.artists ?? '', artist_runs: playback.now.artistRuns })} />
							{/if}
						</div>
						<div class="mt-0.5 flex items-center gap-1.5 text-sm font-medium text-white/75 drop-shadow-[0_1px_6px_rgba(0,0,0,0.45)] truncate">
							<span class="truncate pointer-events-auto">
								<ArtistLine
									runs={playback.now?.artistRuns}
									text={playback.now?.artists ?? ''}
									class="text-white/75 hover:text-white transition-colors"
								/>
							</span>
							{#if playback.now?.audioQuality}
								<AudioQualityBadge quality={playback.now?.audioQuality} size="sm" class="shrink-0" />
							{/if}
						</div>
					</div>
					{#if playback.now && !api.isLocalId(playback.now.videoId)}
						<div class="flex items-center gap-1 shrink-0 transition-opacity duration-300 ease-out {controlsVisible ? 'opacity-100 pointer-events-auto' : 'opacity-0 pointer-events-none'}">
							<button
								type="button"
								onclick={toggleLike}
								class="flex h-9 w-9 cursor-pointer items-center justify-center rounded-full text-white/80 transition-colors hover:bg-white/10 hover:text-white"
								aria-label="Like track"
							>
								<span
									class="inline-flex"
									class:animate-heart-pop={justLiked}
									onanimationend={() => (justLiked = false)}
								>
									<HugeiconsIcon
										icon={FavouriteIcon}
										class="h-5 w-5 {playback.rating === 'like' ? 'fill-primary text-primary' : ''}"
									/>
								</span>
							</button>
							{#if currentSong}
								<TrackMenu
									song={currentSong}
									onAdd={() => openAddToPlaylist(currentSong)}
									triggerClass="text-white/80 hover:bg-white/10 hover:text-white cursor-pointer"
								/>
							{/if}
						</div>
					{/if}
				</div>

				<!-- Slide-up playback controls dock (hidden after 3s idle, slides up smoothly on cursor activity) -->
				<div
					class="fixed inset-x-0 bottom-0 z-20 bg-gradient-to-t from-black/80 via-black/45 to-transparent px-10 pt-10 pb-7 sm:px-14 transition-all duration-300 ease-out {controlsVisible ? 'translate-y-0 opacity-100 pointer-events-auto' : 'translate-y-full opacity-0 pointer-events-none'}"
				>
					<div class="w-full">
						<div class="flex items-center gap-3">
							<span class="w-10 text-right text-xs font-medium tabular-nums text-white/75">
								{fmt(currentPos)}
							</span>
							<div class="flex-1">
								{#if prefs.waveformSeekbar}
									<WaveformSeekbar
										position={currentPos}
										duration={durationNum || 0}
										height={22}
										barCount={96}
										onSeek={(v) => (seekDrag = v)}
										onCommit={(v) => {
											seekDrag = null;
											handleSeek(v);
										}}
									/>
								{:else}
									<input
										type="range"
										class="range theater-range w-full cursor-pointer"
										style="--pct:{progressPct}%"
										min="0"
										max={durationNum || 0}
										value={currentPos}
										oninput={onSeekInput}
										onchange={onSeekCommit}
										aria-label="Seek position"
									/>
								{/if}
							</div>
							<span class="w-10 text-left text-xs font-medium tabular-nums text-white/75">
								{playback.now?.duration ?? fmt(durationNum)}
							</span>
						</div>

						<div class="mt-4 grid grid-cols-3 items-center gap-4">
							<!-- Left: Queue source label -->
							<div class="min-w-0 truncate text-xs font-semibold uppercase tracking-widest text-white/60">
								{playback.queue.sourceName || 'Nocturne Music'}
							</div>

							<!-- Center: Transport -->
							<div class="flex items-center justify-center gap-4 sm:gap-5">
								<button
									type="button"
									onclick={() => api.toggleShuffle()}
									class="relative flex h-9 w-9 cursor-pointer items-center justify-center rounded-full text-white/75 transition-colors hover:bg-white/10 hover:text-white"
									aria-label="Shuffle"
								>
									<HugeiconsIcon icon={ShuffleIcon} class="h-4.5 w-4.5 {playback.queue.shuffle ? 'text-primary' : ''}" />
									{#if playback.queue.shuffle}
										<span class="absolute bottom-1 left-1/2 -translate-x-1/2 size-1 rounded-full bg-primary"></span>
									{/if}
								</button>
								<button
									type="button"
									onclick={() => handlePrevTrack()}
									class="flex h-10 w-10 cursor-pointer items-center justify-center rounded-full text-white/90 transition-colors hover:bg-white/10 hover:text-white"
									aria-label="Previous track"
								>
									<HugeiconsIcon icon={PreviousIcon} class="h-6 w-6" />
								</button>
								<button
									type="button"
									onclick={() => handleTogglePause()}
									class="flex h-12 w-12 cursor-pointer items-center justify-center rounded-full bg-white text-black shadow-lg transition hover:scale-105 active:scale-95"
									aria-label={playback.paused ? 'Play' : 'Pause'}
								>
									<HugeiconsIcon
									icon={PauseIcon}
									altIcon={PlayIcon}
									showAlt={playback.paused}
									class="h-6 w-6 fill-current"
								/>
								</button>
								<button
									type="button"
									onclick={() => handleNextTrack()}
									class="flex h-10 w-10 cursor-pointer items-center justify-center rounded-full text-white/90 transition-colors hover:bg-white/10 hover:text-white"
									aria-label="Next track"
								>
									<HugeiconsIcon icon={NextIcon} class="h-6 w-6" />
								</button>
								<button
									type="button"
									onclick={cycleRepeat}
									class="relative flex h-9 w-9 cursor-pointer items-center justify-center rounded-full text-white/75 transition-colors hover:bg-white/10 hover:text-white"
									aria-label="Repeat: {repeat}"
								>
									<HugeiconsIcon
										icon={RepeatIcon}
										altIcon={RepeatOne01Icon}
										showAlt={repeat === 'one'}
										class="h-4.5 w-4.5 {repeat !== 'off' ? 'text-primary' : ''}"
									/>
									{#if repeat !== 'off'}
										<span class="absolute bottom-1 left-1/2 -translate-x-1/2 size-1 rounded-full bg-primary"></span>
									{/if}
								</button>
							</div>

							<!-- Right: Panels, Volume & Exit -->
							<div class="flex items-center justify-end gap-2">
								<button
									type="button"
									onclick={() => {
										if (userShowPanel && activeTab === 'lyrics') {
											userShowPanel = false;
										} else {
											activeTab = 'lyrics';
											userShowPanel = true;
										}
									}}
									class="flex h-9 w-9 cursor-pointer items-center justify-center rounded-full transition-colors hover:bg-white/10 hover:text-white {userShowPanel && activeTab === 'lyrics' ? 'text-primary' : 'text-white/75'}"
									aria-label="Lyrics"
									title="Lyrics (L)"
								>
									<HugeiconsIcon icon={Mic01Icon} class="h-4.5 w-4.5" />
								</button>
								<button
									type="button"
									onclick={() => {
										if (userShowPanel && activeTab === 'queue') {
											userShowPanel = false;
										} else {
											activeTab = 'queue';
											userShowPanel = true;
										}
									}}
									class="flex h-9 w-9 cursor-pointer items-center justify-center rounded-full transition-colors hover:bg-white/10 hover:text-white {userShowPanel && activeTab === 'queue' ? 'text-primary' : 'text-white/75'}"
									aria-label="Queue"
									title="Queue (Q)"
								>
									<HugeiconsIcon icon={Queue01Icon} class="h-4.5 w-4.5" />
								</button>
								<button
									type="button"
									onclick={() => {
										if (userShowPanel && activeTab === 'comments') {
											userShowPanel = false;
										} else {
											activeTab = 'comments';
											userShowPanel = true;
										}
									}}
									class="flex h-9 w-9 cursor-pointer items-center justify-center rounded-full transition-colors hover:bg-white/10 hover:text-white {userShowPanel && activeTab === 'comments' ? 'text-primary' : 'text-white/75'}"
									aria-label="Comments"
									title="Comments (C)"
								>
									<HugeiconsIcon icon={Comment01Icon} class="h-4.5 w-4.5" />
								</button>
								<div class="hidden sm:flex items-center gap-2 ml-1">
									<button
										type="button"
										onclick={toggleMute}
										class="flex h-8 w-8 cursor-pointer items-center justify-center rounded-full text-white/75 transition-colors hover:bg-white/10 hover:text-white"
										aria-label={playback.volume === 0 ? 'Unmute' : 'Mute'}
									>
										<HugeiconsIcon
											icon={VolumeHighIcon}
											altIcon={VolumeMute02Icon}
											showAlt={playback.volume === 0}
											class="h-4 w-4"
										/>
									</button>
									<input
										type="range"
										class="range w-24 cursor-pointer"
										style="--pct:{playback.volume}%"
										min="0"
										max="100"
										value={playback.volume}
										onpointerdown={() => (volDragging = true)}
										oninput={(e) => dragVolume(Number(e.currentTarget.value))}
										onchange={(e) => commitVolume(Number(e.currentTarget.value))}
										aria-label="Volume"
									/>
								</div>
								<button
									type="button"
									onclick={() => (np.fullscreenOpen = false)}
									class="ml-1 flex h-9 w-9 cursor-pointer items-center justify-center rounded-full text-white/75 transition-colors hover:bg-white/10 hover:text-white"
									aria-label="Exit Fullscreen (Esc)"
									title="Exit Fullscreen (Esc)"
								>
									<HugeiconsIcon icon={Cancel01Icon} class="h-4.5 w-4.5" />
								</button>
							</div>
						</div>
					</div>
				</div>
			</main>
		{:else}
			<!-- Nocturne Fullscreen Layout: Unified single tree so album art glides smoothly between centered & two-column -->
			<main
				class="mx-auto flex h-full w-full max-w-[100rem] min-h-0 items-center justify-center px-8 pb-6 pt-2 sm:px-12 xl:px-16 transition-[gap] duration-500 ease-[cubic-bezier(0.22,1,0.36,1)] {userShowPanel
					? 'gap-10 xl:gap-20 portrait:flex-col portrait:gap-5 portrait:px-6 portrait:pb-4'
					: 'gap-0'}"
			>
				<!-- Left / Center Section: Cover & Playback Transport -->
				<section
					class="relative flex shrink-0 flex-col items-center justify-center transition-[width,max-width] duration-500 ease-[cubic-bezier(0.22,1,0.36,1)] {userShowPanel
						? 'w-full max-w-sm sm:max-w-md xl:max-w-[26rem] portrait:max-w-md'
						: 'w-full max-w-lg sm:max-w-xl'}"
					onwheel={wheelVolume}
				>
					<!-- Artwork Card: Smoothly resizes & glides when toggling Lyrics/Queue/Comments -->
					<div
						role="button"
						tabindex="0"
						onclick={() => handleTogglePause()}
						onkeydown={(e) => (e.key === 'Enter' || e.key === ' ') && handleTogglePause()}
						class="group/art relative aspect-square overflow-hidden rounded-3xl ring-1 ring-white/10 shadow-2xl transition-[width,max-width,max-height,transform] duration-500 ease-[cubic-bezier(0.22,1,0.36,1)] hover:scale-[1.01] cursor-pointer {userShowPanel
							? 'w-full max-h-[44vh] max-w-[19rem] sm:max-w-[23rem] lg:max-w-[26rem] portrait:max-h-[28vh] portrait:max-w-[28vh]'
							: 'w-full max-h-[52vh] max-w-[22rem] sm:max-w-[28rem] lg:max-w-[32rem]'}"
						title={playback.paused ? 'Play' : 'Pause'}
					>
						{#if coverSrc}
							<img
								src={coverSrc}
								alt={playback.now?.title ?? 'Album Art'}
								class="h-full w-full object-cover transition duration-500 group-hover/art:scale-102"
								in:fade={{ duration: 250 }}
							/>
							{#if prefs.animatedAlbumArt && canvasUrl}
								<!-- svelte-ignore a11y_media_has_caption -->
								<video
									bind:this={canvasVideoEl}
									src={canvasUrl}
									autoplay
									loop
									muted
									playsinline
									onloadeddata={() => (canvasReady = true)}
									oncanplay={() => (canvasReady = true)}
									class="pointer-events-none absolute inset-0 h-full w-full object-cover transition-opacity duration-700 ease-out {canvasReady ? 'opacity-100' : 'opacity-0'} group-hover/art:scale-102"
								></video>
							{/if}
						{:else}
							<div class="flex h-full w-full items-center justify-center bg-muted text-muted-foreground/40">
								<HugeiconsIcon icon={MusicNote01Icon} class="h-24 w-24" />
							</div>
						{/if}

						<!-- Subtle play/pause hover overlay -->
						<div class="pointer-events-none absolute inset-0 flex items-center justify-center bg-black/20 opacity-0 transition-opacity duration-200 group-hover/art:opacity-100">
							<div class="flex h-12 w-12 items-center justify-center rounded-full bg-black/60 text-white backdrop-blur-md shadow-lg">
								<HugeiconsIcon
									icon={PauseIcon}
									altIcon={PlayIcon}
									showAlt={playback.paused}
									class="h-6 w-6 fill-current"
								/>
							</div>
						</div>
					</div>

					<!-- Track Info & Metadata -->
					<div class="mt-6 w-full {userShowPanel ? 'text-left portrait:mt-4' : 'max-w-lg text-left'}">
						<div class="flex items-center justify-between gap-4">
							<div class="min-w-0 flex-1">
								<div class="flex items-center gap-2 min-w-0">
									<h2 class="font-heading text-2xl sm:text-3xl font-extrabold tracking-tight text-foreground truncate">
										{playback.now?.title ?? 'Nothing playing'}
									</h2>
									{#if playback.now}
										<AiBadge verdict={isSongAi({ artists: playback.now.artists ?? '', artist_runs: playback.now.artistRuns })} />
									{/if}
								</div>
								<div class="mt-1 flex items-center gap-2 text-sm sm:text-base font-medium text-muted-foreground">
									{#if playback.now?.explicit}
										<ExplicitIcon class="h-3.5 w-3.5 shrink-0" />
									{/if}
									<ArtistLine
										runs={playback.now?.artistRuns}
										text={playback.now?.artists ?? ''}
										class="text-muted-foreground hover:text-foreground transition-colors"
									/>
									<AudioQualityBadge quality={playback.now?.audioQuality} size="sm" class="shrink-0" />
								</div>
							</div>

							<!-- Like & 3-dot Menu (always kept visible even when idle) -->
							{#if playback.now && !api.isLocalId(playback.now.videoId)}
								<div class="flex items-center gap-1 shrink-0">
									<Button
										variant="ghost"
										size="icon-sm"
										onclick={toggleLike}
										aria-label="Like track"
										class="hover:text-foreground cursor-pointer"
									>
										<span
											class="inline-flex"
											class:animate-heart-pop={justLiked}
											onanimationend={() => (justLiked = false)}
										>
											<HugeiconsIcon
												icon={FavouriteIcon}
												class="h-5 w-5 {playback.rating === 'like' ? 'fill-current text-primary' : 'text-muted-foreground'}"
											/>
										</span>
									</Button>
									{#if currentSong}
										<TrackMenu
											song={currentSong}
											onAdd={() => openAddToPlaylist(currentSong)}
											triggerClass="hover:text-foreground cursor-pointer"
										/>
									{/if}
								</div>
							{/if}
						</div>

						<!-- Auto-minimizing Seek, Transport & Volume (hidden after 3s idle) -->
						<div
							class="transition-all duration-300 ease-out {controlsVisible
								? 'max-h-[280px] opacity-100 translate-y-0 pointer-events-auto'
								: 'max-h-0 opacity-0 translate-y-3 overflow-hidden pointer-events-none'}"
						>
							<!-- Upstream-style Seek Scrubber -->
							<div class="mt-6 w-full">
								{#if prefs.waveformSeekbar}
									<WaveformSeekbar
										position={currentPos}
										duration={durationNum || 0}
										height={26}
										barCount={72}
										onSeek={(v) => (seekDrag = v)}
										onCommit={(v) => {
											seekDrag = null;
											handleSeek(v);
										}}
									/>
								{:else}
									<input
										type="range"
										class="range theater-range w-full cursor-pointer"
										style="--pct:{progressPct}%"
										min="0"
										max={durationNum || 0}
										value={currentPos}
										oninput={onSeekInput}
										onchange={onSeekCommit}
										aria-label="Seek position"
									/>
								{/if}
								<div class="mt-2 flex justify-between text-xs font-medium tabular-nums text-muted-foreground">
									<span>{fmt(currentPos)}</span>
									<span>{playback.now?.duration ?? fmt(durationNum)}</span>
								</div>
							</div>

							<!-- Playback Transport Controls -->
							<div class="mt-4 flex items-center justify-center gap-4 sm:gap-6">
								<Button
									variant="ghost"
									size="icon-sm"
									onclick={() => api.toggleShuffle()}
									class="relative text-muted-foreground hover:text-foreground cursor-pointer"
									aria-label="Shuffle"
								>
									<HugeiconsIcon icon={ShuffleIcon} class="h-4 w-4 {playback.queue.shuffle ? 'text-primary' : ''}" />
									{#if playback.queue.shuffle}
										<span class="absolute bottom-0.5 left-1/2 -translate-x-1/2 size-1 rounded-full bg-primary pointer-events-none"></span>
									{/if}
								</Button>
								<Button
									variant="ghost"
									size="icon"
									onclick={() => handlePrevTrack()}
									class="text-foreground hover:text-primary cursor-pointer"
									aria-label="Previous track"
								>
									<HugeiconsIcon icon={PreviousIcon} class="h-6 w-6" />
								</Button>
								<button
									type="button"
									onclick={() => handleTogglePause()}
									class="flex h-14 w-14 items-center justify-center rounded-full bg-primary text-primary-foreground shadow-lg shadow-primary/25 transition hover:scale-105 active:scale-95 cursor-pointer"
									aria-label={playback.paused ? 'Play' : 'Pause'}
								>
									<HugeiconsIcon
										icon={PauseIcon}
										altIcon={PlayIcon}
										showAlt={playback.paused}
										class="h-7 w-7 fill-current"
									/>
								</button>
								<Button
									variant="ghost"
									size="icon"
									onclick={() => handleNextTrack()}
									class="text-foreground hover:text-primary cursor-pointer"
									aria-label="Next track"
								>
									<HugeiconsIcon icon={NextIcon} class="h-6 w-6" />
								</Button>
								<Button
									variant="ghost"
									size="icon-sm"
									onclick={cycleRepeat}
									class="relative text-muted-foreground hover:text-foreground cursor-pointer"
									aria-label="Repeat: {repeat}"
								>
									<HugeiconsIcon
										icon={RepeatIcon}
										altIcon={RepeatOne01Icon}
										showAlt={repeat === 'one'}
										class="h-4 w-4 {repeat !== 'off' ? 'text-primary' : ''}"
									/>
									{#if repeat !== 'off'}
										<span class="absolute bottom-0.5 left-1/2 -translate-x-1/2 size-1 rounded-full bg-primary pointer-events-none"></span>
									{/if}
								</Button>
							</div>

							<!-- Volume Slider Under Transport -->
							<div class="mt-4 flex items-center justify-center gap-3">
								<button
									type="button"
									onclick={toggleMute}
									class="flex h-8 w-8 cursor-pointer items-center justify-center rounded-full text-muted-foreground transition-colors hover:bg-foreground/10 hover:text-foreground"
									aria-label={playback.volume === 0 ? 'Unmute' : 'Mute'}
								>
									<HugeiconsIcon
										icon={VolumeHighIcon}
											altIcon={VolumeMute02Icon}
											showAlt={playback.volume === 0}
										class="h-4 w-4"
									/>
								</button>
								<input
									type="range"
									class="range w-32 sm:w-36 cursor-pointer"
									style="--pct:{playback.volume}%"
									min="0"
									max="100"
									value={playback.volume}
									onpointerdown={() => (volDragging = true)}
									oninput={(e) => dragVolume(Number(e.currentTarget.value))}
									onchange={(e) => commitVolume(Number(e.currentTarget.value))}
									aria-label="Volume"
								/>
								<span class="w-8 text-left text-xs font-medium tabular-nums text-muted-foreground">
									{playback.volume}%
								</span>
							</div>
						</div>
					</div>
				</section>

				<!-- Right Section: Smoothly expands/slides from right alongside the artwork glide -->
				<div
					class="relative flex min-h-0 h-[82vh] flex-col overflow-hidden transition-[flex-basis,flex-grow,max-width,opacity,transform] duration-500 ease-[cubic-bezier(0.22,1,0.36,1)] {userShowPanel
						? 'flex-[1_1_0%] max-w-[54rem] opacity-100 translate-x-0 pointer-events-auto portrait:h-auto portrait:w-full portrait:max-w-2xl portrait:translate-y-0'
						: 'flex-[0_0_0%] max-w-0 opacity-0 translate-x-10 pointer-events-none portrait:h-0 portrait:w-full portrait:max-w-2xl portrait:translate-x-0 portrait:translate-y-6'}"
					aria-hidden={!userShowPanel}
				>
					{#if userShowPanel}
						{#if activeTab === 'lyrics'}
							<section class="relative flex h-full w-full min-h-0 flex-col overflow-hidden [mask-image:linear-gradient(to_bottom,transparent_0%,black_6%,black_94%,transparent_100%)]">
								<LyricsView expanded={true} />
							</section>
						{:else if activeTab === 'queue'}
							<section class="relative flex h-full w-full min-h-0 flex-col overflow-hidden rounded-2xl border border-white/15 bg-card/40 dark:bg-black/35 backdrop-blur-2xl shadow-2xl p-3">
								<QueueList />
							</section>
						{:else if activeTab === 'comments'}
							<section class="relative flex h-full w-full min-h-0 flex-col overflow-hidden rounded-2xl border border-white/15 bg-card/40 dark:bg-black/35 backdrop-blur-2xl shadow-2xl p-4">
								<CommentsView videoId={playback.now?.videoId} />
							</section>
						{/if}
					{/if}
				</div>
			</main>
		{/if}
	</div>

	<!-- Limusic v1.3.0 "Up Next" preview card (Slides in near track end) -->
	{#if showUpNext && nextSong}
		<div
			transition:fly={{ y: 24, duration: 350 }}
			class="fixed bottom-8 right-8 z-30 flex items-center gap-3.5 rounded-2xl border border-white/20 bg-black/60 p-2.5 pr-4 backdrop-blur-2xl shadow-2xl text-left max-w-xs sm:max-w-sm select-none"
		>
			<img
				src={thumb(nextSong.thumbnail, 120)}
				alt={nextSong.title}
				class="h-12 w-12 rounded-xl object-cover ring-1 ring-white/10 shrink-0 shadow-md"
			/>
			<div class="min-w-0 flex-1">
				<div class="text-[10px] font-bold uppercase tracking-wider text-primary">Up Next</div>
				<div class="truncate text-xs font-semibold text-white">{nextSong.title}</div>
				<div class="truncate text-[11px] text-white/70">{nextSong.artists}</div>
			</div>
			<Button
				variant="ghost"
				size="icon-sm"
				onclick={() => api.nextTrack()}
				class="h-8 w-8 rounded-full bg-white/15 hover:bg-white/25 text-white shrink-0 cursor-pointer transition-transform hover:scale-105 active:scale-95"
				aria-label="Play next track now"
				title="Play next track now"
			>
				<HugeiconsIcon icon={NextIcon} class="h-4 w-4 fill-current" />
			</Button>
		</div>
	{/if}
</div>

<style>
	.theater-range::-webkit-slider-runnable-track {
		height: 6px;
	}
	.theater-range::-webkit-slider-thumb {
		margin-top: -4px;
		height: 14px;
		width: 14px;
	}
</style>
