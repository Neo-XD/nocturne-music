<script lang="ts">
	import './layout.css';
	import favicon from '$lib/assets/icon.png';
	import { ModeWatcher } from 'mode-watcher';
	import { HugeiconsIcon } from '@hugeicons/svelte';
	import {
		CheckmarkCircle02Icon,
		AlertCircleIcon,
		InformationCircleIcon
	} from '@hugeicons/core-free-icons';
	import { browser } from '$app/environment';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { onMount } from 'svelte';
	import { getCurrentWindow } from '@tauri-apps/api/window';
	import { fly, fade, slide } from 'svelte/transition';
	import { cubicOut } from 'svelte/easing';
	import { theme, appearance, applyArtworkAccent, prewarmArtworkAccent, initTheme, watchLinkedTheme } from '$lib/theme.svelte';
	import { thumb } from '$lib/thumb';
	import { blockForeignDrag, dragScroll } from '$lib/dnd';
	import { notePress, skipSelectClick, suppressNative } from '$lib/menu';
	import Sidebar from '$lib/components/Sidebar.svelte';
	import Titlebar from '$lib/components/Titlebar.svelte';
	import ResizeBorders from '$lib/components/ResizeBorders.svelte';
	import PlayerBar from '$lib/components/PlayerBar.svelte';
	import QueuePanel from '$lib/components/QueuePanel.svelte';
	import LyricsPanel from '$lib/components/LyricsPanel.svelte';
	import AddToPlaylist from '$lib/components/AddToPlaylist.svelte';
	import SettingsDialog from '$lib/components/SettingsDialog.svelte';
	import Onboarding from '$lib/components/Onboarding.svelte';
	import KaraokeSetupDialog from '$lib/components/KaraokeSetupDialog.svelte';
	import UpdateDialog from '$lib/components/UpdateDialog.svelte';
	import ShareDialog from '$lib/components/ShareDialog.svelte';
	import ChannelPicker from '$lib/components/ChannelPicker.svelte';
	import ListenTogether from '$lib/components/ListenTogether.svelte';
	import ListenTogetherRequestDialog from '$lib/components/ListenTogetherRequestDialog.svelte';
	import LinkDialog from '$lib/components/LinkDialog.svelte';
	import LinkSharePrompt from '$lib/components/LinkSharePrompt.svelte';
	import DownloadQualityDialog from '$lib/components/DownloadQualityDialog.svelte';
	import UpgradeQualityDialog from '$lib/components/UpgradeQualityDialog.svelte';
	import MiniPlayer from '$lib/components/MiniPlayer.svelte';
	import NowPlaying from '$lib/components/NowPlaying.svelte';
	import NowPlayingSidebar from '$lib/components/NowPlayingSidebar.svelte';
	import DevicesSidebar from '$lib/components/DevicesSidebar.svelte';
	import FullscreenPlayer from '$lib/components/FullscreenPlayer.svelte';
	import AnimatedArtwork from '$lib/components/AnimatedArtwork.svelte';

	import VideoSurface from '$lib/components/VideoSurface.svelte';
	import CommandPalette from '$lib/components/CommandPalette.svelte';
	import KeyboardShortcuts from '$lib/components/KeyboardShortcuts.svelte';
	import LyricSelectorModal from '$lib/components/LyricSelectorModal.svelte';
	import { Button } from '$lib/components/ui/button';
	import { lyricSelector } from '$lib/lyric-selector.svelte';
	import { auth, initApp, np, playback, prefs, ui } from '$lib/player.svelte';
	import { watchLimusic } from '$lib/limusic.svelte';
	import { initAiFilter } from '$lib/aifilter.svelte';
	import { win, initWin, setWindowFullscreen, onFullscreenExit } from '$lib/win.svelte';
	import { initZoom } from '$lib/zoom';
	import { initShortcuts } from '$lib/shortcuts.svelte';
	import * as api from '$lib/api';
	import { REWIND_DISMISSED_KEY, shouldShowRewindPopup } from '$lib/rewind';
	import {
		updateState,
		installUpdate,
		openDownloadPage,
		checkForUpdatesQuiet,
		QUIET_INTERVAL_MS
	} from '$lib/updater.svelte';
	import { openExternal } from '$lib/api';

	let { children } = $props();
	const tabbed = $derived(np.open && appearance.tabbedPlayer);

	// Right sidebar: only 1 right sidebar can be active at a time.
	// Closing a sidebar cleanly closes it without resurrecting any previous sidebar.
	type RightSidebarId = 'np' | 'queue' | 'lyrics' | 'devices';
	const allowsNowPlayingSidebar = $derived(prefs.appLayout === 'default');
	let activeRightSidebar = $state<RightSidebarId | null>(np.sidebarOpen ? 'np' : null);

	$effect(() => {
		if (!allowsNowPlayingSidebar && activeRightSidebar === 'np') {
			activeRightSidebar = null;
			np.sidebarOpen = false;
		}
	});

	function toggleRightSidebar(id: RightSidebarId) {
		if (tabbed && (id === 'queue' || id === 'lyrics')) {
			np.tab = id;
			return;
		}
		if (id === 'np') {
			if (!allowsNowPlayingSidebar) {
				np.open = !np.open;
				return;
			}
			// Read visibility before clearing np.open so clicking `i` over NowPlaying opens the sidebar.
			const wasVisible = activeRightSidebar === 'np' && !np.open;
			np.open = false;
			if (wasVisible) {
				np.sidebarOpen = false;
				activeRightSidebar = null;
			} else {
				np.sidebarOpen = true;
				activeRightSidebar = 'np';
			}
			return;
		}
		if (activeRightSidebar === id) {
			activeRightSidebar = null;
		} else {
			np.sidebarOpen = false;
			activeRightSidebar = id;
		}
	}

	function closeRightSidebar(id?: RightSidebarId) {
		if (!id || activeRightSidebar === id) {
			if (activeRightSidebar === 'np') {
				np.sidebarOpen = false;
			}
			activeRightSidebar = null;
		}
	}

	let npSidebarWidth = $state(
		browser
			? Math.min(650, Math.max(280, parseInt(localStorage.getItem('nowPlayingSidebarWidth') || '384', 10) || 384))
			: 384
	);
	let lyricsSidebarWidth = $state(
		browser
			? Math.min(650, Math.max(280, parseInt(localStorage.getItem('lyricsSidebarWidth') || '320', 10) || 320))
			: 320
	);
	let lyricsExpanded = $state(false);
	let isResizingSidebar = $state(false);

	const currentSidebarWidth = $derived.by(() => {
		if (!activeRightSidebar) return 0;
		if (activeRightSidebar === 'np') return npSidebarWidth;
		if (activeRightSidebar === 'lyrics') return lyricsSidebarWidth;
		if (activeRightSidebar === 'devices') return 352;
		return 320; // queue
	});

	const queueOpen = $derived(!tabbed && activeRightSidebar === 'queue');
	const lyricsOpen = $derived(!tabbed && activeRightSidebar === 'lyrics');
	const devicesOpen = $derived(activeRightSidebar === 'devices');
	const npSidebarOpen = $derived(activeRightSidebar === 'np' && !np.open);

	// Tabbed Now Playing owns Queue and Lyrics. Clear the external panel's source of truth so it
	// cannot render alongside the matching tab or reappear when Now Playing closes.
	$effect.pre(() => {
		if (tabbed && (activeRightSidebar === 'queue' || activeRightSidebar === 'lyrics')) {
			activeRightSidebar = null;
		}
	});

	$effect(() => {
		if (np.open) return;
		if (np.sidebarOpen && activeRightSidebar === null) {
			activeRightSidebar = 'np';
		} else if (!np.sidebarOpen && activeRightSidebar === 'np') {
			activeRightSidebar = null;
		} else {
			np.sidebarOpen = npSidebarOpen;
		}
	});
	$effect(() => {
		np.devicesOpen = devicesOpen;
	});

	// "Adapt colors to artwork": re-run on every track change and on the toggle itself. The 120px
	// cover is the one the player bar has already loaded, so this costs no extra request.
	$effect(() => {
		applyArtworkAccent(
			appearance.artworkAccent ? thumb(playback.now?.thumbnail, 120) : null
		);
	});
	// Same colour, one track early. Reading it off the queue instead of the track change means the
	// palette starts moving on the frame the artwork swaps, not after a fetch and a decode.
	$effect(() => {
		if (!appearance.artworkAccent) return;
		const q = playback.queue;
		prewarmArtworkAccent(thumb(q.items[q.currentIndex + 1]?.thumbnail, 120));
	});

	// The mini player runs this same SPA in a second window (Rust `mini.rs`), so the window label is
	// what tells the two apart: `mini` gets the widget instead of the app chrome, and none of the
	// routes below it are ever rendered. Constant for the window's lifetime.
	const isMini =
		browser &&
		(() => {
			try {
				return getCurrentWindow().label === 'mini';
			} catch {
				return false;
			}
		})();

	// Apply the saved accent color before the first paint (ssr=false → nothing renders until now).
	if (browser) initTheme();

	let rewindPromptOpen = $state(false);
	const rewindYear = new Date().getFullYear();

	function dismissRewindPrompt() {
		try {
			localStorage.setItem(REWIND_DISMISSED_KEY, String(rewindYear));
		} catch {}
		rewindPromptOpen = false;
	}

	function openRewindFromPrompt() {
		dismissRewindPrompt();
		void goto('/rewind');
	}

	// Mirrors the condition that renders FullscreenPlayer, so a track ending cannot leave the window fullscreen with no overlay.
	$effect(() => {
		void setWindowFullscreen(np.fullscreenOpen && !!playback.now);
	});

	// Wire the Tauri event bridge once for the whole app; teardown on destroy. Check for an update
	// on every app open (silent unless one exists).
	onMount(() => {
		if (isMini) return initApp(true);
		// First: it reveals the window (see initWin).
		const teardownWin = initWin();
		onFullscreenExit(() => (np.fullscreenOpen = false));
		checkForUpdatesQuiet();
		const updateTimer = setInterval(checkForUpdatesQuiet, QUIET_INTERVAL_MS);
		const teardownApp = initApp();
		const teardownLimusic = watchLimusic();
		const teardownAiFilter = initAiFilter();
		const teardownThemeSync = watchLinkedTheme();
		try {
			if (!localStorage.getItem('nocturne_onboarding_done')) {
				ui.onboardingOpen = true;
			}
		} catch {}
		void (async () => {
			try {
				const dismissed = localStorage.getItem(REWIND_DISMISSED_KEY);
				const now = new Date();
				if (now.getMonth() === 11 && dismissed !== String(now.getFullYear())) {
					const [local, lfm] = await Promise.all([
						api.getLocalStats(365).catch(() => null),
						api.lastfmStatus().catch(() => null)
					]);
					const hasData = (local?.totalPlays ?? 0) > 0 || !!lfm?.connected;
					if (shouldShowRewindPopup(now, hasData, dismissed)) {
						rewindPromptOpen = true;
					}
				}
			} catch {}
		})();
		const teardownZoom = initZoom();
		const teardownShortcuts = initShortcuts();
		return () => {
			clearInterval(updateTimer);
			teardownApp();
			teardownLimusic();
			teardownAiFilter();
			teardownThemeSync();
			teardownWin();
			teardownZoom();
			teardownShortcuts();
		};
	});

	function handleGlobalClick(e: MouseEvent) {
		const target = (e.target as HTMLElement)?.closest?.('a');
		if (!target) return;
		const href = target.getAttribute('href');
		if (
			href &&
			(href.startsWith('http://') || href.startsWith('https://')) &&
			(target.target === '_blank' ||
				target.getAttribute('rel')?.includes('external') ||
				target.getAttribute('rel')?.includes('noreferrer') ||
				!href.startsWith(window.location.origin))
		) {
			e.preventDefault();
			openExternal(href).catch((err) => console.error('Failed to open external URL:', err));
		}
	}
</script>

<!-- oncontextmenu: the app's own menus handle their right-click and stop the event, so anything
     that reaches the window is a place where WebKit would have offered back / reload / inspect.
     Text fields and selections keep the native menu (see `suppressNative`). -->
<svelte:window
	ondragover={blockForeignDrag}
	ondrop={blockForeignDrag}
	oncontextmenu={suppressNative}
	onpointerdowncapture={notePress}
	onclickcapture={skipSelectClick}
	onclick={handleGlobalClick}
	onkeydown={(e) => {
		if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement || e.target instanceof HTMLSelectElement) return;
		if (np.fullscreenOpen || np.open) return;
		if (e.key === 'PageDown' || e.key === 'PageUp' || e.key === 'Home' || e.key === 'End') {
			const main = document.querySelector('main[data-main-scroll]');
			if (!main) return;
			const step = Math.round(main.clientHeight * 0.85);
			if (e.key === 'PageDown') {
				e.preventDefault();
				main.scrollBy({ top: step, behavior: 'smooth' });
			} else if (e.key === 'PageUp') {
				e.preventDefault();
				main.scrollBy({ top: -step, behavior: 'smooth' });
			} else if (e.key === 'Home') {
				e.preventDefault();
				main.scrollTo({ top: 0, behavior: 'smooth' });
			} else if (e.key === 'End') {
				e.preventDefault();
				main.scrollTo({ top: main.scrollHeight, behavior: 'smooth' });
			}
		}
	}}
/>

<svelte:head><link rel="icon" href={favicon} /></svelte:head>
<ModeWatcher />

<!-- The mini player is the whole window when it is the window: no titlebar, no sidebar, no routes,
     and no toasts (a banner would cover most of a 560x180 widget). -->
{#if isMini}
	<MiniPlayer />
{:else}
	<!-- The window itself is transparent; this root paints the background and, when not maximized,
	     rounds the corners (the compositor can't round an undecorated window for us). -->
	<div
		data-app-layout={prefs.appLayout}
		class="relative flex h-screen flex-col overflow-hidden bg-background text-foreground {win.maximized ||
		win.fullscreen
			? ''
			: 'rounded-lg'}"
	>
		<!-- Glassy Theme: Solid Base Underlayer + Warped/Blurred Animated Album Art Background -->
		{#if theme.id === 'glassy' && !np.open}
			<div class="pointer-events-none absolute inset-0 z-0 overflow-hidden select-none bg-background">
				{#if !appearance.reduceMotion && appearance.glassyWarp > 0}
					<AnimatedArtwork
						src={playback.now?.thumbnail ? thumb(playback.now.thumbnail, 256) : null}
						class="absolute inset-0 h-full w-full scale-125 object-cover transition-all duration-700"
						style="opacity: {appearance.glassyLightness}; filter: saturate({Math.round(appearance.glassySaturation * 100)}%);"
						intensity={appearance.glassyWarp}
						speed={appearance.glassySpeed}
						blur={appearance.glassyBlur}
					/>
				{:else if playback.now?.thumbnail}
					<img
						src={thumb(playback.now.thumbnail, 512)}
						alt=""
						class="absolute inset-0 h-full w-full object-cover scale-125 transition-all duration-700"
						style="opacity: {appearance.glassyLightness}; filter: blur({Math.min(appearance.glassyBlur, 24)}px) saturate({Math.round(appearance.glassySaturation * 100)}%);"
					/>
				{:else}
					<div
						class="absolute inset-0 bg-gradient-to-br from-primary/20 via-background to-secondary/30"
					></div>
				{/if}
				<div class="absolute inset-0 bg-background/25 dark:bg-black/25"></div>
			</div>
		{/if}

		<ResizeBorders />
		<Titlebar />
		<!-- relative: the queue and lyrics panels are absolute overlays inside it (see QueuePanel). -->
		<div class="relative z-10 flex min-h-0 flex-1">
			<Sidebar />
			<div class="relative flex flex-1 min-w-0 flex-col overflow-hidden">
				{#if prefs.appLayout === 'applemusic'}
					<!-- Concave SVG corner fillets + continuous left border connecting sidebar to content without a backdrop-filter root -->
					<svg
						aria-hidden="true"
						viewBox="0 0 22 22"
						class="pointer-events-none absolute top-0 left-0 z-30 h-[22px] w-[22px]"
					>
						<path d="M0,0 L22,0 A22,22 0 0,0 0,22 Z" class="fill-sidebar/85 dark:fill-[#0d0d10]/85" />
						<path d="M22,0.5 A21.5,21.5 0 0,0 0.5,22" fill="none" stroke-width="1" class="stroke-border/60 dark:stroke-white/[0.12]" />
					</svg>
					<div
						aria-hidden="true"
						class="pointer-events-none absolute top-[22px] bottom-[22px] left-0 z-30 w-px bg-border/60 dark:bg-white/[0.12]"
					></div>
					<svg
						aria-hidden="true"
						viewBox="0 0 22 22"
						class="pointer-events-none absolute bottom-0 left-0 z-30 h-[22px] w-[22px]"
					>
						<path d="M0,22 L22,22 A22,22 0 0,1 0,0 Z" class="fill-sidebar/85 dark:fill-[#0d0d10]/85" />
						<path d="M0.5,0 A21.5,21.5 0 0,0 22,21.5" fill="none" stroke-width="1" class="stroke-border/60 dark:stroke-white/[0.12]" />
					</svg>
				{/if}

			<!-- dragScroll: dragging a card up to home's Shortcuts grid has to be possible from anywhere in
			     the feed, so aiming at the top edge scrolls this container while the drag is in flight. -->
			<main
				data-main-scroll
				style="contain: layout style;"
				class="min-w-0 flex-1 overflow-y-auto {prefs.appLayout === 'applemusic' ? 'pt-2' : ''}"
				{@attach dragScroll}
			>
				<!-- Remount the current page on sign-in/out or manual refresh so it refetches. -->
				{#key `${auth.epoch}:${ui.epoch}`}
					{#key page.url.pathname}
						<div class="min-h-full {prefs.appLayout === 'applemusic' ? 'pb-28' : ''}" in:fly={{ y: 8, duration: 220, easing: cubicOut }}>
							{@render children()}
						</div>
					{/key}
				{/key}
			</main>
				{#if prefs.appLayout === 'applemusic'}
					<div
						class="pointer-events-none absolute bottom-4 left-0 right-0 z-40 flex justify-center px-4"
						transition:fly={{ y: 24, duration: 250, easing: cubicOut }}
					>
						<div class="pointer-events-auto flex justify-center w-full">
							<PlayerBar
								onToggleQueue={() => toggleRightSidebar('queue')}
								queueOpen={tabbed ? np.tab === 'queue' : queueOpen}
								onToggleLyrics={() => toggleRightSidebar('lyrics')}
								lyricsOpen={tabbed ? np.tab === 'lyrics' : lyricsOpen}
								onToggleDevices={() => toggleRightSidebar('devices')}
								devicesOpen={devicesOpen}
								onToggleNowPlayingSidebar={() => toggleRightSidebar('np')}
							/>
						</div>
					</div>
				{/if}
			</div>
			<!-- Always mounted, unlike the player view below it: it owns the one <video> element, which
			     has to keep playing while the view is closed. It renders nothing but a zero-sized
			     parking container until the view borrows the picture. -->
			<VideoSurface />
			{#if np.open && playback.now}<NowPlaying {queueOpen} {lyricsOpen} />{/if}
			{#if activeRightSidebar && (activeRightSidebar !== 'np' || (allowsNowPlayingSidebar && playback.now && !np.open))}
				{@const isExpandedLyrics = activeRightSidebar === 'lyrics' && lyricsExpanded}
				<div
					class={isExpandedLyrics
						? 'contents'
						: `relative z-20 flex h-full shrink-0 flex-col overflow-hidden will-change-[width] ${isResizingSidebar
								? 'transition-none'
								: 'transition-[width] duration-[320ms] ease-[cubic-bezier(0.22,1,0.36,1)]'}`}
					style={isExpandedLyrics ? undefined : `width: min(${currentSidebarWidth}px, 50vw); contain: layout style; transform: translateZ(0);`}
					transition:slide={{ axis: 'x', duration: 300, easing: cubicOut }}
				>
					<!-- Fixed inner width prevents inner content from reflowing/stuttering while the sidebar slides open/shut. -->
					<div
						class={isExpandedLyrics ? 'contents' : 'relative h-full shrink-0 overflow-hidden'}
						style={isExpandedLyrics ? undefined : `width: min(${currentSidebarWidth}px, 50vw);`}
					>
						{#key activeRightSidebar}
							<div
								class={isExpandedLyrics ? 'contents' : 'h-full w-full'}
								in:fade={{ duration: 160 }}
							>
								{#if activeRightSidebar === 'lyrics'}
									<LyricsPanel
										onClose={() => closeRightSidebar('lyrics')}
										onWidthChange={(w) => (lyricsSidebarWidth = w)}
										onResizingChange={(r) => (isResizingSidebar = r)}
										onExpandedChange={(e) => (lyricsExpanded = e)}
									/>
								{:else if activeRightSidebar === 'queue'}
									<QueuePanel onClose={() => closeRightSidebar('queue')} />
								{:else if activeRightSidebar === 'devices'}
									<DevicesSidebar onClose={() => closeRightSidebar('devices')} />
								{:else if activeRightSidebar === 'np'}
									<NowPlayingSidebar
										onClose={() => closeRightSidebar('np')}
										onOpenQueue={() => toggleRightSidebar('queue')}
										onOpenLyrics={() => toggleRightSidebar('lyrics')}
										onWidthChange={(w) => (npSidebarWidth = w)}
										onResizingChange={(r) => (isResizingSidebar = r)}
									/>
								{/if}
							</div>
						{/key}
					</div>
				</div>
			{/if}
		</div>
		{#if playback.now && prefs.appLayout !== 'applemusic'}
			<div class="relative z-30" transition:fly={{ y: 64, duration: 200, easing: cubicOut }}>
				<PlayerBar
					onToggleQueue={() => toggleRightSidebar('queue')}
					queueOpen={tabbed ? np.tab === 'queue' : queueOpen}
					onToggleLyrics={() => toggleRightSidebar('lyrics')}
					lyricsOpen={tabbed ? np.tab === 'lyrics' : lyricsOpen}
					onToggleDevices={() => toggleRightSidebar('devices')}
					devicesOpen={devicesOpen}
					onToggleNowPlayingSidebar={() => toggleRightSidebar('np')}
				/>
			</div>
		{/if}
	</div>

	<CommandPalette />
	<KeyboardShortcuts />
	<AddToPlaylist />
	<ShareDialog />
	<SettingsDialog />
	<Onboarding />
	<KaraokeSetupDialog />
	<UpdateDialog />
	<ChannelPicker />
	<ListenTogether />
	<ListenTogetherRequestDialog />
	<LinkDialog />
	<LinkSharePrompt />
	<DownloadQualityDialog />
	<UpgradeQualityDialog />
	{#if lyricSelector.request}
		{@const request = lyricSelector.request}
		<LyricSelectorModal
			bind:open={lyricSelector.open}
			videoId={request.videoId}
			initialTitle={request.initialTitle}
			initialArtist={request.initialArtist}
			album={request.album}
			duration={request.duration}
		/>
	{/if}

	{#if np.fullscreenOpen && playback.now}
		<FullscreenPlayer />
	{/if}

	{#if rewindPromptOpen}
		<div
			transition:fade={{ duration: 180 }}
			class="fixed inset-0 z-[110] flex items-center justify-center bg-black/55 p-4 backdrop-blur-sm"
		>
			<div
				class="w-full max-w-sm rounded-3xl border border-white/15 bg-card/95 p-6 shadow-2xl backdrop-blur-xl"
			>
				<div class="text-[11px] font-bold uppercase tracking-[0.14em] text-violet-300">
					Nocturne Rewind · {rewindYear}
				</div>
				<h2 class="mt-2 text-2xl font-bold tracking-tight text-foreground">
					Your year in sound is ready
				</h2>
				<p class="mt-2 text-sm text-muted-foreground">
					Explore your top artists, tracks, listening peak hours, and shareable story card.
				</p>
				<div class="mt-5 flex items-center justify-end gap-2">
					<Button variant="ghost" size="sm" onclick={dismissRewindPrompt} class="cursor-pointer">
						Later
					</Button>
					<Button size="sm" onclick={openRewindFromPrompt} class="cursor-pointer rounded-full px-4">
						Open Rewind
					</Button>
				</div>
			</div>
		</div>
	{/if}

	<!-- The two notification banners below run at z-[100]. Dialogs and menus sit at z-50 and portal to
	     <body>, so a z-50 banner loses the tie on DOM order and hides behind an open modal. -->
	{#if updateState.available && !updateState.dialogOpen}
		<div
			transition:fly={{ y: 16, duration: 220, easing: cubicOut }}
			class="fixed bottom-24 left-1/2 z-[100] flex -translate-x-1/2 items-center gap-3 rounded-lg border bg-card px-4 py-2 text-sm shadow-lg"
		>
			<span>Update available — v{updateState.available.version}</span>
			<Button size="sm" onclick={() => (updateState.dialogOpen = true)}>
				{updateState.installing ? 'Viewing…' : 'View update'}
			</Button>
			{#if !updateState.installing}
				<button
					class="text-muted-foreground hover:text-foreground"
					aria-label="Dismiss"
					onclick={() => (updateState.available = null)}>✕</button
				>
			{/if}
		</div>
	{/if}

	{#if ui.toast}
		{@const t = ui.toast}
		<div
			transition:fly={{ y: 16, duration: 220, easing: cubicOut }}
			class="fixed bottom-40 left-1/2 z-[100] flex -translate-x-1/2 items-center gap-2 rounded-lg border bg-card px-4 py-2 text-sm shadow-lg"
		>
			<!-- Three branches instead of a ternary on `icon`: HugeiconsIcon freezes `icon` at mount, so a
			     new toast replacing a visible one would keep the old glyph. -->
			{#if t.kind === 'success'}
				<HugeiconsIcon icon={CheckmarkCircle02Icon} class="h-4 w-4 shrink-0 text-primary" />
			{:else if t.kind === 'error'}
				<HugeiconsIcon icon={AlertCircleIcon} class="h-4 w-4 shrink-0 text-destructive" />
			{:else}
				<HugeiconsIcon
					icon={InformationCircleIcon}
					class="h-4 w-4 shrink-0 text-muted-foreground"
				/>
			{/if}
			{t.msg}
		</div>
	{/if}
{/if}
