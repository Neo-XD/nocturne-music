<script lang="ts">
	import { fade, fly } from 'svelte/transition';
	import AiBadge from './AiBadge.svelte';
	import { isSongAi } from '$lib/aifilter.svelte';
	import { cubicOut } from 'svelte/easing';
	import { HugeiconsIcon } from '@hugeicons/svelte';
	import {
		Cancel01Icon,
		FavouriteIcon,
		Add01Icon,
		PlayIcon,
		PauseIcon,
		MusicNote01Icon,
		Video01Icon,
		VideoOffIcon,
		UserIcon,
		Queue01Icon,
		Mic01Icon,
		InfinityIcon,
		ArrowRight01Icon,
		FullScreenIcon,
		Maximize01Icon,
		Minimize01Icon
	} from '@hugeicons/core-free-icons';
	import { goto } from '$app/navigation';
	import { Button } from '$lib/components/ui/button';
	import * as api from '$lib/api';
	import type { ArtistPage, SongItem } from '$lib/api';
	import {
		playback,
		prefs,
		np,
		lyricsSync,
		toggleNowPlayingLike,
		openAddToPlaylist,
		wheelVolume
	} from '$lib/player.svelte';
	import { thumb } from '$lib/thumb';
	import { getSongMotionArtwork } from '$lib/canvas';
	import ExplicitIcon from './ExplicitIcon.svelte';
	import ArtistLine from './ArtistLine.svelte';
	import Marquee from './Marquee.svelte';
	import TrackMenu from './TrackMenu.svelte';
	import LyricsSyncDock from './LyricsSyncDock.svelte';
	import LyricsView from './LyricsView.svelte';

	let {
		onClose,
		onOpenQueue,
		onOpenLyrics,
		onWidthChange,
		onResizingChange
	}: {
		onClose: () => void;
		onOpenQueue?: () => void;
		onOpenLyrics?: () => void;
		onWidthChange?: (width: number) => void;
		onResizingChange?: (resizing: boolean) => void;
	} = $props();

	// --- Artist Info Fetching ---
	let artistInfo = $state<ArtistPage | null>(null);
	let loadingArtist = $state(false);

	$effect(() => {
		const artistId = playback.now?.artistId;
		artistInfo = null;
		if (!artistId || api.isLocalId(artistId)) return;

		let cancelled = false;
		loadingArtist = true;
		api.getArtist(artistId)
			.then((data) => {
				if (!cancelled) artistInfo = data;
			})
			.catch(() => {})
			.finally(() => {
				if (!cancelled) loadingArtist = false;
			});

		return () => {
			cancelled = true;
		};
	});

	let expandedLyrics = $state(false);

	// Resizable sidebar width (280px - 650px)
	let sidebarWidth = $state(
		typeof localStorage !== 'undefined'
			? Math.min(650, Math.max(280, parseInt(localStorage.getItem('nowPlayingSidebarWidth') || '320', 10) || 320))
			: 320
	);

	function startResize(e: MouseEvent) {
		e.preventDefault();
		const startX = e.clientX;
		const startWidth = sidebarWidth;
		onResizingChange?.(true);

		function onMouseMove(ev: MouseEvent) {
			const delta = startX - ev.clientX;
			const newWidth = Math.min(650, Math.max(280, Math.round(startWidth + delta)));
			sidebarWidth = newWidth;
			onWidthChange?.(newWidth);
			try {
				localStorage.setItem('nowPlayingSidebarWidth', newWidth.toString());
			} catch {}
		}

		function onMouseUp() {
			onResizingChange?.(false);
			window.removeEventListener('mousemove', onMouseMove);
			window.removeEventListener('mouseup', onMouseUp);
		}

		window.addEventListener('mousemove', onMouseMove);
		window.addEventListener('mouseup', onMouseUp);
	}

	$effect(() => {
		onWidthChange?.(sidebarWidth);
	});

	// --- Like State Animation ---
	let justLiked = $state(false);
	function toggleLike() {
		if (playback.rating !== 'like') justLiked = true;
		toggleNowPlayingLike();
	}

	// --- Queue Items ---
	const currentSong = $derived.by(() => {
		const cur = playback.queue.items[playback.queue.currentIndex];
		return cur?.video_id === playback.now?.videoId ? cur : null;
	});

	const albumId = $derived(
		currentSong && !api.isLocalId(currentSong.video_id) ? currentSong.album_id : undefined
	);

	function openAlbum() {
		if (albumId) {
			goto(`/album/${encodeURIComponent(albumId)}`);
		}
	}

	const nextSong = $derived.by<SongItem | null>(() => {
		const items = playback.queue.items;
		const nextIndex = playback.queue.currentIndex + 1;
		if (nextIndex >= 0 && nextIndex < items.length) {
			return items[nextIndex];
		}
		return null;
	});

	// --- Music Video Logic ---
	let wantVideo = $state(true);
	let videoUrl = $state<string | null>(null);
	let videoEl = $state<HTMLVideoElement | null>(null);
	const canVideo = $derived(prefs.musicVideos && !!playback.now?.isVideo);
	const showVideo = $derived(canVideo && wantVideo && !!videoUrl);

	$effect(() => {
		const id = playback.now?.videoId;
		videoUrl = null;
		if (!id || !canVideo || !wantVideo) return;
		let cancelled = false;
		api.videoStream(id, 480)
			.then((u) => !cancelled && (videoUrl = u))
			.catch(() => {});
		return () => {
			cancelled = true;
		};
	});

	$effect(() => {
		if (videoEl && showVideo) {
			const onTimeUpdate = () => {
				if (!videoEl || playback.paused) return;
				const audioPos = playback.position;
				const videoPos = videoEl.currentTime;
				if (Math.abs(audioPos - videoPos) > 0.3) {
					videoEl.currentTime = audioPos;
				}
			};
			videoEl.addEventListener('timeupdate', onTimeUpdate);
			return () => videoEl?.removeEventListener('timeupdate', onTimeUpdate);
		}
	});

	$effect(() => {
		if (videoEl) {
			if (playback.paused) {
				videoEl.pause();
			} else if (showVideo) {
				videoEl.play().catch(() => {});
			}
		}
	});

	// --- Animated Album Art (Canvas / Motion Video) Logic ---
	let canvasUrl = $state<string | null>(null);
	let canvasReady = $state(false);
	let canvasVideoEl = $state<HTMLVideoElement | null>(null);

	$effect(() => {
		const now = playback.now;
		canvasUrl = null;
		canvasReady = false;
		if (!now || !prefs.animatedAlbumArt || showVideo) return;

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
			} else if (canvasUrl && !showVideo) {
				canvasVideoEl.play().catch(() => {});
			}
		}
	});

	const sourceTitle = $derived(playback.queue.sourceName || 'Now Playing');
</script>

<aside
	style={prefs.floatingSidebarRight ? 'width: calc(100% - 1rem); height: calc(100% - 1rem);' : 'width: 100%; height: 100%;'}
	class="info-sidebar relative z-10 flex max-w-[90vw] shrink-0 flex-col select-none overflow-hidden transition-[border-radius,margin] duration-200 {prefs.floatingSidebarRight
		? 'app-floating-panel m-2 rounded-2xl border border-border/70 bg-card/90 shadow-2xl backdrop-blur-xl'
		: 'h-full border-l border-border/70 bg-card/90 shadow-2xl backdrop-blur-2xl rounded-none m-0'}"
>
	<!-- Draggable left edge resize handle -->
	<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div
		class="absolute left-0 top-0 bottom-0 w-1.5 hover:w-2 hover:bg-primary/50 cursor-col-resize z-30 transition-all select-none"
		onmousedown={startResize}
		role="separator"
		aria-orientation="vertical"
		tabindex="-1"
		title="Drag to resize sidebar"
	></div>

	<!-- Header -->
	<div class="flex items-center justify-between border-b px-4 py-3 shrink-0">
		<div class="flex items-center gap-2">
			<HugeiconsIcon icon={MusicNote01Icon} class="h-4 w-4 text-primary" />
			<h2 class="font-heading text-sm font-semibold tracking-tight">Now Playing</h2>
		</div>
		<div class="flex items-center gap-1">
			<Button
				variant="ghost"
				size="icon-sm"
				onclick={() => (np.fullscreenOpen = true)}
				aria-label="Open fullscreen player"
				class="hover:text-foreground"
				title="Fullscreen (F)"
			>
				<HugeiconsIcon icon={FullScreenIcon} class="h-4 w-4" />
			</Button>
			<Button
				variant="ghost"
				size="icon-sm"
				onclick={onClose}
				aria-label="Close now playing"
				class="hover:text-foreground"
			>
				<HugeiconsIcon icon={Cancel01Icon} class="h-4 w-4" />
			</Button>
		</div>
	</div>

	<!-- Scrollable Content Body -->
	<div class="min-h-0 flex-1 overflow-y-auto p-4 space-y-5">
		<!-- Large Artwork / Music Video Header -->
		<div class="group relative aspect-square w-full overflow-hidden rounded-2xl border bg-muted shadow-lg">
			{#if showVideo}
				<!-- svelte-ignore a11y_media_has_caption -->
				<video
					bind:this={videoEl}
					src={videoUrl ?? ''}
					autoplay
					muted
					playsinline
					class="h-full w-full object-cover"
				></video>
				<button
					onclick={() => (wantVideo = false)}
					class="absolute right-2 top-2 z-10 flex h-7 items-center gap-1 rounded-full bg-black/60 px-2 text-[11px] font-medium text-white backdrop-blur-md transition hover:bg-black/80"
					title="Switch to album artwork"
				>
					<HugeiconsIcon icon={VideoOffIcon} class="h-3.5 w-3.5" />
					<span>Audio</span>
				</button>
			{:else}
				{#if playback.now?.thumbnail}
					{#if albumId}
						<button
							type="button"
							onclick={openAlbum}
							class="group/art relative h-full w-full cursor-pointer overflow-hidden p-0 border-0 bg-transparent text-left focus:outline-none"
							title={currentSong?.album ? `Go to album: ${currentSong.album}` : 'Go to album'}
							aria-label={currentSong?.album ? `Go to album: ${currentSong.album}` : 'Go to album'}
						>
							<img
								src={thumb(playback.now.thumbnail, 1080)}
								alt={playback.now?.title ?? 'Album Art'}
								class="h-full w-full object-cover transition duration-500 group-hover/art:scale-105"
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
									class="pointer-events-none absolute inset-0 h-full w-full object-cover transition-opacity duration-700 ease-out {canvasReady ? 'opacity-100' : 'opacity-0'} group-hover/art:scale-105"
								></video>
							{/if}
							<div
								class="pointer-events-none absolute inset-0 z-10 flex items-center justify-center bg-black/25 opacity-0 backdrop-blur-2xs transition-opacity duration-200 group-hover/art:opacity-100"
							>
								<span
									class="rounded-full bg-black/60 px-3 py-1 text-xs font-medium text-white shadow-md backdrop-blur-md"
								>
									View Album
								</span>
							</div>
						</button>
					{:else}
						<div class="relative h-full w-full overflow-hidden">
							<img
								src={thumb(playback.now.thumbnail, 1080)}
								alt={playback.now?.title ?? 'Album Art'}
								class="h-full w-full object-cover transition duration-500 group-hover:scale-105"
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
									class="pointer-events-none absolute inset-0 h-full w-full object-cover transition-opacity duration-700 ease-out {canvasReady ? 'opacity-100' : 'opacity-0'} group-hover:scale-105"
								></video>
							{/if}
						</div>
					{/if}
				{:else}
					<div class="flex h-full w-full items-center justify-center text-muted-foreground">
						<HugeiconsIcon icon={MusicNote01Icon} class="h-16 w-16" />
					</div>
				{/if}

				{#if canVideo}
					<button
						onclick={() => (wantVideo = true)}
						class="absolute right-2 top-2 z-10 flex h-7 items-center gap-1 rounded-full bg-black/60 px-2 text-[11px] font-medium text-white backdrop-blur-md transition hover:bg-black/80"
						title="Watch music video"
					>
						<HugeiconsIcon icon={Video01Icon} class="h-3.5 w-3.5 text-primary" />
						<span>Video</span>
					</button>
				{/if}
			{/if}
		</div>

		<!-- Track Title, Artists & Primary Actions -->
		<div class="space-y-2">
			<div class="flex items-start justify-between gap-3">
				<div class="min-w-0 flex-1">
					<div class="flex items-center gap-1.5 min-w-0">
						<h3 class="font-heading text-lg font-bold leading-tight text-foreground truncate">
							{playback.now?.title ?? 'Nothing playing'}
						</h3>
						{#if playback.now}
							<AiBadge verdict={isSongAi({ artists: playback.now.artists ?? '', artist_runs: playback.now.artistRuns })} />
						{/if}
					</div>
					<div class="mt-0.5 truncate text-sm text-muted-foreground">
						<ArtistLine
							runs={playback.now?.artistRuns}
							text={playback.now?.artists ?? 'Unknown artist'}
							class="block max-w-full text-sm text-muted-foreground hover:text-foreground"
						/>
					</div>
				</div>

				{#if playback.now}
					<div class="flex items-center gap-0.5 shrink-0 pt-0.5">
						{#if !api.isLocalId(playback.now.videoId)}
							<Button
								variant="ghost"
								size="icon-sm"
								onclick={toggleLike}
								aria-label="Like"
								class="hover:text-primary"
							>
								<span
									class="inline-flex"
									class:animate-heart-pop={justLiked}
									onanimationend={() => (justLiked = false)}
								>
									<HugeiconsIcon
										icon={FavouriteIcon}
										class="h-4.5 w-4.5 {playback.rating === 'like'
											? 'fill-current text-primary'
											: 'text-muted-foreground'}"
									/>
								</span>
							</Button>
							<Button
								variant="ghost"
								size="icon-sm"
								onclick={() => {
									const now = playback.now!;
									openAddToPlaylist({
										video_id: now.videoId,
										title: now.title,
										artists: now.artists,
										artist_id: now.artistId,
										thumbnail: now.thumbnail,
										duration: now.duration
									});
								}}
								aria-label="Add to playlist"
							>
								<HugeiconsIcon icon={Add01Icon} class="h-4.5 w-4.5 text-muted-foreground" />
							</Button>
						{/if}
						{#if currentSong}
							<TrackMenu
								song={currentSong}
								onAdd={() => openAddToPlaylist(currentSong!)}
								triggerClass="inline-flex size-8 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition hover:bg-muted hover:text-foreground"
							/>
						{/if}
					</div>
				{/if}
			</div>
		</div>

		<div class="overflow-hidden rounded-xl border border-border/80 bg-muted/40 p-4 transition-all shadow-sm">
			<div class="flex items-center justify-between pb-3">
				<div class="flex items-center gap-1.5">
					<HugeiconsIcon icon={Mic01Icon} class="h-4 w-4 text-primary" />
					<span class="text-xs font-bold uppercase tracking-wider text-foreground">Lyrics</span>
				</div>
				<button
					onclick={() => (expandedLyrics = !expandedLyrics)}
					class="flex items-center gap-1 rounded px-1.5 py-0.5 text-xs font-semibold text-primary hover:bg-primary/10 cursor-pointer"
				>
					{expandedLyrics ? 'Collapse' : 'Expand'}
					<HugeiconsIcon icon={expandedLyrics ? Minimize01Icon : Maximize01Icon} class="h-3 w-3" />
				</button>
			</div>

			<!-- Lyrics Container with full unified LyricsView engine -->
			<div class="overflow-hidden transition-all duration-300 {expandedLyrics ? 'h-96' : 'h-52'} flex flex-col">
				<LyricsView compact={true} />
			</div>
		</div>

		<!-- About the Artist Card (Spotify-Style) -->
		{#if playback.now?.artistId || playback.now?.artists}
			<div class="overflow-hidden rounded-xl border bg-muted/40 p-4 transition-colors hover:bg-muted/60">
				<div class="flex items-center justify-between pb-3">
					<span class="text-xs font-bold uppercase tracking-wider text-muted-foreground">About the artist</span>
					{#if playback.now?.artistId}
						<button
							onclick={() => goto(`/artist/${encodeURIComponent(playback.now!.artistId!)}`)}
							class="flex items-center gap-1 text-xs font-semibold text-primary hover:underline"
						>
							View profile
							<HugeiconsIcon icon={ArrowRight01Icon} class="h-3 w-3" />
						</button>
					{/if}
				</div>

				<div class="flex items-center gap-3">
					<div class="relative h-14 w-14 shrink-0 overflow-hidden rounded-full bg-muted shadow">
						{#if artistInfo?.thumbnail}
							<img src={thumb(artistInfo.thumbnail, 120)} alt="" class="h-full w-full object-cover" />
						{:else if playback.now?.thumbnail}
							<img src={thumb(playback.now.thumbnail, 120)} alt="" class="h-full w-full object-cover" />
						{:else}
							<div class="flex h-full w-full items-center justify-center bg-muted text-muted-foreground">
								<HugeiconsIcon icon={UserIcon} class="h-6 w-6" />
							</div>
						{/if}
					</div>

					<div class="min-w-0 flex-1">
						<div class="truncate text-sm font-bold text-foreground">
							{artistInfo?.name || playback.now?.artists || 'Artist'}
						</div>
						{#if artistInfo?.subscribers}
							<div class="text-xs text-muted-foreground">
								{artistInfo.subscribers} subscribers
							</div>
						{:else if artistInfo?.monthlyListeners}
							<div class="text-xs text-muted-foreground">
								{artistInfo.monthlyListeners} monthly listeners
							</div>
						{/if}
					</div>
				</div>

				{#if artistInfo?.description}
					<p class="mt-3 line-clamp-3 text-xs leading-relaxed text-muted-foreground">
						{artistInfo.description}
					</p>
				{/if}
			</div>
		{/if}

		<!-- Next in Queue Card -->
		{#if nextSong}
			<div class="rounded-xl border bg-muted/40 p-4">
				<div class="flex items-center justify-between pb-2.5">
					<span class="text-xs font-bold uppercase tracking-wider text-muted-foreground">Next in queue</span>
					{#if onOpenQueue}
						<button
							onclick={onOpenQueue}
							class="text-xs font-semibold text-primary hover:underline"
						>
							Open queue
						</button>
					{/if}
				</div>

				<div class="flex items-center gap-3">
					<div class="h-10 w-10 shrink-0 overflow-hidden rounded-lg bg-muted">
						{#if nextSong.thumbnail}
							<img src={thumb(nextSong.thumbnail, 96)} alt="" class="h-full w-full object-cover" />
						{:else}
							<div class="flex h-full w-full items-center justify-center text-muted-foreground/50">
								<HugeiconsIcon icon={MusicNote01Icon} class="h-4 w-4" />
							</div>
						{/if}
					</div>
					<div class="min-w-0 flex-1">
						<div class="flex items-center gap-1.5 min-w-0">
							<div class="truncate text-xs font-semibold text-foreground">{nextSong.title}</div>
							<AiBadge verdict={isSongAi(nextSong)} />
						</div>
						<div class="truncate text-[11px] text-muted-foreground">{nextSong.artists}</div>
					</div>
				</div>
			</div>
		{/if}

		<!-- Quick Lyrics / Queue Switcher Buttons -->
		<div class="flex items-center gap-2 pt-1">
			{#if onOpenLyrics}
				<Button
					variant="outline"
					size="sm"
					class="flex-1 gap-2 text-xs"
					onclick={onOpenLyrics}
				>
					<HugeiconsIcon icon={Mic01Icon} class="h-3.5 w-3.5" />
					Full Lyrics
				</Button>
			{/if}
			{#if onOpenQueue}
				<Button
					variant="outline"
					size="sm"
					class="flex-1 gap-2 text-xs"
					onclick={onOpenQueue}
				>
					<HugeiconsIcon icon={Queue01Icon} class="h-3.5 w-3.5" />
					Full Queue
				</Button>
			{/if}
		</div>
	</div>
</aside>
