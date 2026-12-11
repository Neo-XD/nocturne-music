<script lang="ts">
	// Custom titlebar (the window runs undecorated — tauri.conf `decorations: false`). Everything
	// on the bar is a drag region except the buttons; double-click maximizes (handled by Tauri's
	// drag region itself). Right cluster: Last.fm scrobbler | separator | minimize / maximize /
	// close — per the design, the scrobbler lives with the window controls but visually apart.
	// Account (sign in/out) sits first in that cluster, in its own component.
	import { onMount } from 'svelte';
	import { afterNavigate } from '$app/navigation';
	import { getCurrentWindow } from '@tauri-apps/api/window';
	import { HugeiconsIcon } from '@hugeicons/svelte';
	import {
		ArrowLeft01Icon,
		ArrowRight01Icon,
		MinusSignIcon,
		SquareIcon,
		Cancel01Icon,
		MinimizeScreenIcon,
		FullScreenIcon,
		CheckmarkCircle01Icon,
		Loading03Icon,
		HotspotOfflineIcon,
		UserGroup02Icon,
		Link04Icon,
		Home01Icon,
		Refresh03Icon,
		Settings01Icon,
		Sun01Icon,
		Moon02Icon
	} from '@hugeicons/core-free-icons';
	import { page } from '$app/state';
	import { smoothToggleMode } from '$lib/theme.svelte';
	import LastFmIcon from './LastFmIcon.svelte';
	import DiscordIcon from './DiscordIcon.svelte';
	import AccountMenu from './AccountMenu.svelte';
	import TopSearchBar from './TopSearchBar.svelte';
	import logo from '$lib/assets/icon.png';
	import * as api from '$lib/api';
	import { np, prefs, openMiniPlayer, toast, ui, refreshView, downloaded, toggleOfflineMode } from '$lib/player.svelte';
	import { theme } from '$lib/theme.svelte';
	import { lt } from '$lib/lt.svelte';
	import { anchorMenu, fitMenu, NO_ANCHOR, toBody } from '$lib/menu';

	function getWin() {
		if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) {
			return getCurrentWindow();
		}
		return null;
	}

	// Back/forward. `depth` is how many history entries deep the session is, `deepest` how far it
	// has ever been, so both buttons grey out instead of doing nothing. popstate carries a signed
	// delta (the mouse's side buttons come through here); anything else is a push, which wipes the
	// entries ahead of us.
	let depth = $state(0);
	let deepest = $state(0);
	let innerWidth = $state(typeof window !== 'undefined' ? window.innerWidth : 1200);
	const MIN_ALLOWED_WINDOW_WIDTH = 900;
	const isThin = $derived(innerWidth <= MIN_ALLOWED_WINDOW_WIDTH + 4);
	afterNavigate((nav) => {
		if (nav.type === 'enter') depth = deepest = 0;
		else if (nav.delta !== undefined) depth = Math.max(0, depth + nav.delta);
		else deepest = depth += 1;
	});

	// Last.fm connection state. `connecting` is UI-local: set on click, cleared by the
	// `lastfm-state` event (success, failure, or timeout) — the backend always answers.
	let connected = $state(false);
	let username = $state<string | null>(null);
	let connecting = $state(false);
	let menuOpen = $state(false);
	let anchor = $state(NO_ANCHOR);

	// Discord Rich Presence — a plain on/off toggle of the `discord_rpc` setting (the backend
	// connects/clears the presence the moment it flips). Optimistic; reverted on failure.
	let discordOn = $state(false);

	async function toggleDiscord() {
		const next = !discordOn;
		discordOn = next;
		try {
			await api.setSetting('discord_rpc', next ? 'true' : 'false');
			toast.success(next ? 'Discord presence on' : 'Discord presence off');
		} catch (e) {
			discordOn = !next;
			toast.error(String(e));
		}
	}

	onMount(() => {
		api.getSettings()
			.then((s) => (discordOn = s.discord_rpc === 'true'))
			.catch(() => {});
		api.lastfmStatus()
			.then((s) => {
				connected = s.connected;
				username = s.username ?? null;
			})
			.catch(() => {});
		const sub = api.onLastfmState((s) => {
			const wasConnecting = connecting;
			connecting = false;
			connected = s.connected;
			username = s.username ?? null;
			if (s.error) toast.error(s.error);
			else if (s.connected) toast.success(`Scrobbling as ${s.username}`);
			else if (!wasConnecting) toast.success('Last.fm disconnected');
		});
		return () => sub.then((u) => u());
	});

	async function onScrobblerClick(e: MouseEvent) {
		if (connecting) {
			// A second click cancels the pending browser authorization. The `lastfm-state` event it
			// triggers clears the spinner (and, arriving while `connecting`, stays toast-silent).
			api.lastfmDisconnect().catch(() => {});
			return;
		}
		if (connected) {
			openMenu(e);
			return;
		}
		connecting = true;
		try {
			await api.lastfmConnect();
			toast('Approve Nocturne in your browser');
		} catch (err) {
			connecting = false;
			const msg = String(err);
			if (msg.includes('API key') || msg.includes('not configured') || msg.includes('not found')) {
				ui.settingsOpen = true;
				toast.error('Please enter your Last.fm API Key and Secret in Settings.');
			} else {
				toast.error(msg);
			}
		}
	}

	function openMenu(e: MouseEvent) {
		anchor = anchorMenu(e, { align: 'right' });
		menuOpen = true;
	}

	function disconnect() {
		menuOpen = false;
		api.lastfmDisconnect().catch((e) => toast.error(String(e)));
	}

	const scrobblerTitle = $derived(
		connecting
			? 'Connecting to Last.fm — click to cancel'
			: connected
				? `Scrobbling as ${username}`
				: 'Scrobble to Last.fm'
	);
</script>

<svelte:window bind:innerWidth />

{#if prefs.appLayout === 'applemusic'}
	<!-- BitChord-style floating top-right curved notch + invisible drag strip so pages start at top: 0 -->
	<div class="pointer-events-none fixed top-0 left-0 right-0 z-[60] flex h-8 select-none items-start justify-end">
		<div data-tauri-drag-region class="pointer-events-auto h-full flex-1"></div>
		<div
			class="pointer-events-auto flex h-8 items-center gap-0.5 rounded-bl-2xl border-b border-l border-border/40 dark:border-white/[0.1] bg-card/30 dark:bg-black/25 pl-2.5 pr-1.5 backdrop-blur-2xl transition-colors duration-200"
		>
			<button
				class="flex h-6 w-7 items-center justify-center rounded-md text-muted-foreground transition-all duration-150 hover:bg-foreground/10 hover:text-foreground active:scale-95 cursor-pointer"
				onclick={refreshView}
				title="Refresh (F5)"
				aria-label="Refresh"
			>
				<HugeiconsIcon icon={Refresh03Icon} strokeWidth={2.1} class="h-3.5 w-3.5" />
			</button>
			<div class="flex h-6 items-center">
				<AccountMenu />
			</div>
			<button
				class="flex h-6 w-7 items-center justify-center rounded-md text-muted-foreground transition-all duration-150 hover:bg-foreground/10 hover:text-foreground active:scale-95 cursor-pointer {ui.settingsOpen ? 'text-primary' : ''}"
				onclick={() => (ui.settingsOpen = !ui.settingsOpen)}
				title="Settings (Ctrl+;)"
				aria-label="Settings"
			>
				<HugeiconsIcon icon={Settings01Icon} class="h-3.5 w-3.5" />
			</button>
			<div class="mx-1 h-3.5 w-px bg-border/70"></div>
			<button
				class="flex h-6 w-[30px] items-center justify-center rounded-md text-muted-foreground transition-all duration-150 hover:bg-foreground/10 hover:text-foreground active:scale-95"
				onclick={() => getWin()?.minimize()}
				aria-label="Minimize"
			>
				<HugeiconsIcon icon={MinusSignIcon} class="h-3.5 w-3.5" />
			</button>
			<button
				class="flex h-6 w-[30px] items-center justify-center rounded-md text-muted-foreground transition-all duration-150 hover:bg-foreground/10 hover:text-foreground active:scale-95"
				onclick={() => getWin()?.toggleMaximize()}
				aria-label="Maximize"
			>
				<HugeiconsIcon icon={SquareIcon} class="h-3 w-3" />
			</button>
			<button
				class="flex h-6 w-[30px] items-center justify-center rounded-md text-muted-foreground transition-all duration-150 hover:bg-destructive/85 hover:text-white active:scale-95"
				onclick={() => getWin()?.close()}
				aria-label="Close"
			>
				<HugeiconsIcon icon={Cancel01Icon} class="h-3.5 w-3.5" />
			</button>
		</div>
	</div>
{:else}
<!-- `relative` makes this a stacking context, so the account/window dropdowns inside it are capped
     at this z — it must outrank the panels below (LyricsPanel/QueuePanel, z-30). -->
<header
	data-tauri-drag-region
	class="app-titlebar z-[60] flex h-10.5 shrink-0 select-none items-center justify-between {prefs.floatingTopBar
		? 'app-floating-panel mx-2 mt-2 rounded-2xl border border-border/60 bg-card/50 backdrop-blur-xl px-2 shadow-none'
		: 'relative border-b border-border/50 bg-card/50 backdrop-blur-xl px-1 shadow-none'}"
>
	<div data-tauri-drag-region class="flex h-full items-center shrink-0">
		<!-- pointer-events-none: the logo is decoration; clicks on it should drag the window. -->
		<img src={logo} alt="" class="pointer-events-none ml-2 mr-1 h-4 w-4" />

		<!-- Bigger and heavier than the icons on the right: these are navigation, and at their
		     weight the arrow read as decoration and got missed. -->
		{#if prefs.visibleIcons.titlebar.navigation}
			<button
				class="flex h-full w-8 items-center justify-center text-foreground/80 transition-colors hover:bg-accent/10 hover:text-foreground disabled:pointer-events-none disabled:opacity-25"
				onclick={() => history.back()}
				disabled={depth === 0}
				title="Back"
				aria-label="Back"
			>
				<HugeiconsIcon icon={ArrowLeft01Icon} strokeWidth={2.5} class="h-4.5 w-4.5" />
			</button>
			<button
				class="flex h-full w-8 items-center justify-center text-foreground/80 transition-colors hover:bg-accent/10 hover:text-foreground disabled:pointer-events-none disabled:opacity-25"
				onclick={() => history.forward()}
				disabled={depth === deepest}
				title="Forward"
				aria-label="Forward"
			>
				<HugeiconsIcon icon={ArrowRight01Icon} strokeWidth={2.5} class="h-4.5 w-4.5" />
			</button>
			<button
				class="flex h-full w-8 items-center justify-center text-foreground/80 transition-colors hover:bg-accent/10 hover:text-foreground cursor-pointer"
				onclick={refreshView}
				title="Refresh (F5)"
				aria-label="Refresh"
			>
				<HugeiconsIcon icon={Refresh03Icon} strokeWidth={2.2} class="h-4 w-4" />
			</button>
		{#if !prefs.homeInSidebar && prefs.appLayout !== 'applemusic'}
			<a
				href="/"
				class="flex h-full w-8 items-center justify-center text-foreground/80 transition-colors hover:bg-accent/10 hover:text-foreground {page.url.pathname === '/' ? 'text-primary' : ''}"
				title="Home"
				aria-label="Home"
			>
				<HugeiconsIcon icon={Home01Icon} strokeWidth={2.2} class="h-4 w-4" />
			</a>
		{/if}
		{/if}

		{#if prefs.visibleIcons.titlebar.search && isThin}
			<TopSearchBar iconOnly />
		{/if}
	</div>

	<!-- Centered sticky search bar (or drag region on thin windows) -->
	{#if prefs.visibleIcons.titlebar.search && !isThin}
		<div data-tauri-drag-region class="flex flex-1 justify-center items-center mx-2 min-w-0">
			<div data-tauri-drag-region class="flex justify-center items-center w-full max-w-[340px]">
				<TopSearchBar />
			</div>
		</div>
	{:else}
		<div data-tauri-drag-region class="flex-1"></div>
	{/if}

	<div data-tauri-drag-region class="flex h-full items-center shrink-0">
		<AccountMenu />
		<button
			class="flex h-full w-8 items-center justify-center text-muted-foreground transition-colors hover:bg-accent/10 hover:text-foreground cursor-pointer {ui.settingsOpen ? 'text-primary' : ''}"
			onclick={() => (ui.settingsOpen = !ui.settingsOpen)}
			title="Settings (Ctrl+;)"
			aria-label="Settings"
		>
			<HugeiconsIcon icon={Settings01Icon} class="h-4 w-4" />
		</button>
		<div data-tauri-drag-region class="mx-1.5 h-4 w-px bg-border"></div>

		<!-- Paste a YouTube Music link and go to it: the only way into a playlist that is shared by
		     link and never appears in search or the library (#63). -->
		{#if prefs.visibleIcons.titlebar.openLink}
			<button
				class="flex h-full w-8 items-center justify-center text-muted-foreground transition-colors hover:bg-accent/10 hover:text-foreground"
				onclick={() => (ui.linkOpen = true)}
				title="Open link"
				aria-label="Open link"
			>
				<HugeiconsIcon icon={Link04Icon} class="h-4 w-4" />
			</button>
		{/if}

		<!-- Offline mode toggle -->
		<button
			class="flex h-full w-8 items-center justify-center text-muted-foreground transition-colors hover:bg-accent/10 hover:text-foreground {downloaded.offlineMode ? 'text-amber-500 font-semibold' : ''}"
			onclick={toggleOfflineMode}
			title={downloaded.offlineMode ? 'Offline Mode is ON (Playing downloaded & local files only) — Click to turn OFF' : 'Turn ON Offline Mode (block online streams)'}
			aria-label="Offline Mode"
		>
			<span class="relative">
				<HugeiconsIcon icon={HotspotOfflineIcon} class="h-4 w-4" />
				{#if downloaded.offlineMode}
					<span class="absolute -right-0.5 -top-0.5 h-1.5 w-1.5 rounded-full bg-amber-500 ring-[1.5px] ring-background"></span>
				{/if}
			</span>
		</button>

		<!-- Opens the same modal as the home hero's button (one dialog, mounted in +layout). -->
		{#if prefs.visibleIcons.titlebar.listenTogether && ui.musicSource !== 'spotify'}
			<button
				class="flex h-full w-8 items-center justify-center text-muted-foreground transition-colors hover:bg-accent/10 hover:text-foreground {lt.role !==
				'none'
					? 'text-primary'
					: ''}"
				onclick={() => (ui.ltOpen = true)}
				title="Listen Together"
				aria-label="Listen Together"
			>
				<span class="relative">
					<HugeiconsIcon icon={UserGroup02Icon} class="h-4 w-4" />
					{#if lt.role !== 'none'}
						<!-- Discord's status dot with a ping behind it: two layers, because animate-ping
						     scales and fades the element it's on, so a lone dot would blink out. -->
						<span class="absolute -right-0.5 -top-0.5 h-1.5 w-1.5">
							<span class="absolute inset-0 animate-ping rounded-full bg-emerald-500 opacity-75"
							></span>
							<span class="absolute inset-0 rounded-full bg-emerald-500 ring-[1.5px] ring-background"
							></span>
						</span>
					{/if}
				</span>
			</button>
		{/if}

		{#if prefs.visibleIcons.titlebar.discord}
			<button
				class="flex h-full w-8 items-center justify-center text-muted-foreground transition-colors hover:bg-accent/10 hover:text-foreground {discordOn
					? 'text-foreground'
					: ''}"
				onclick={toggleDiscord}
				title={discordOn ? 'Discord presence on — click to turn off' : 'Show what you play on Discord'}
				aria-label="Discord Rich Presence"
			>
				<span class="relative">
					<DiscordIcon class="h-4 w-4" />
					<!-- Presence status dot, Discord-style: green = live, red = off. -->
					<span
						class="absolute -right-0.5 -top-0.5 h-1.5 w-1.5 rounded-full ring-[1.5px] ring-background {discordOn
							? 'bg-emerald-500'
							: 'bg-red-500'}"
					></span>
				</span>
			</button>
		{/if}

		{#if prefs.visibleIcons.titlebar.lastfm}
			<button
				class="flex h-full w-8 items-center justify-center text-muted-foreground transition-colors hover:bg-accent/10 hover:text-foreground {connected
					? 'text-foreground'
					: ''}"
				onclick={onScrobblerClick}
				title={scrobblerTitle}
				aria-label={scrobblerTitle}
			>
				<span class="relative">
					<LastFmIcon class="h-4 w-4 {connecting ? 'animate-pulse opacity-60' : ''}" />
					{#if connecting}
						<HugeiconsIcon
							icon={Loading03Icon}
							strokeWidth={2.5}
							class="absolute -bottom-1.5 -right-2 h-3.5 w-3.5 animate-spin text-primary"
						/>
					{:else if connected}
						<!-- bg-background ring so the badge reads over the icon's stroke. -->
						<HugeiconsIcon
							icon={CheckmarkCircle01Icon}
							strokeWidth={2.5}
							class="absolute -bottom-1.5 -right-2 h-3.5 w-3.5 rounded-full bg-background text-primary"
						/>
					{/if}
				</span>
			</button>
		{/if}

		<!-- Mini player: hides the app to the tray and hands over to the floating widget (mini.rs).
		     It sits with the integrations rather than the window controls because it swaps what
		     you're using, not the size of this window. -->
		{#if prefs.visibleIcons.titlebar.miniPlayer}
			<button
				class="flex h-full w-8 items-center justify-center text-muted-foreground transition-colors hover:bg-accent/10 hover:text-foreground"
				onclick={openMiniPlayer}
				title="Mini player"
				aria-label="Mini player"
			>
				<HugeiconsIcon icon={MinimizeScreenIcon} class="h-4 w-4" />
			</button>
		{/if}

		<!-- Fullscreen player (F11) -->
		{#if prefs.visibleIcons.titlebar.fullscreen}
			<button
				class="flex h-full w-8 items-center justify-center text-muted-foreground transition-colors hover:bg-accent/10 hover:text-foreground {np.fullscreenOpen
					? 'text-primary'
					: ''}"
				onclick={() => (np.fullscreenOpen = !np.fullscreenOpen)}
				title="Fullscreen player (F11)"
				aria-label="Fullscreen player"
			>
				<HugeiconsIcon icon={FullScreenIcon} class="h-4 w-4" />
			</button>
		{/if}

		<!-- Theme mode toggle -->
		{#if prefs.visibleIcons.titlebar.mode !== false}
			<button
				class="flex h-full w-8 items-center justify-center text-muted-foreground transition-colors hover:bg-accent/10 hover:text-foreground cursor-pointer"
				onclick={(e) => smoothToggleMode(e)}
				title="Toggle theme mode"
				aria-label="Toggle theme mode"
			>
				<HugeiconsIcon icon={Sun01Icon} strokeWidth={2} class="h-4 w-4 dark:hidden" />
				<HugeiconsIcon icon={Moon02Icon} strokeWidth={2} class="hidden h-4 w-4 dark:block" />
			</button>
		{/if}

		<div data-tauri-drag-region class="mx-1.5 h-4 w-px bg-border"></div>

		<button
			class="flex h-full w-11 items-center justify-center text-muted-foreground transition-colors hover:bg-accent/10 hover:text-foreground"
			onclick={() => getWin()?.minimize()}
			aria-label="Minimize"
		>
			<HugeiconsIcon icon={MinusSignIcon} class="h-4 w-4" />
		</button>
		<button
			class="flex h-full w-11 items-center justify-center text-muted-foreground transition-colors hover:bg-accent/10 hover:text-foreground"
			onclick={() => getWin()?.toggleMaximize()}
			aria-label="Maximize"
		>
			<HugeiconsIcon icon={SquareIcon} class="h-3.5 w-3.5" />
		</button>
		<button
			class="flex h-full w-11 items-center justify-center text-muted-foreground transition-colors hover:text-destructive"
			onclick={() => getWin()?.close()}
			aria-label="Close"
		>
			<HugeiconsIcon icon={Cancel01Icon} class="h-4 w-4" />
		</button>
	</div>
</header>
{/if}

{#if menuOpen}
	<button
		class="fixed inset-0 z-40 cursor-default"
		onclick={() => (menuOpen = false)}
		aria-label="Close menu"
		{@attach toBody}
	></button>
	<div
		class="fixed z-50 min-w-52 animate-in rounded-lg border border-border/80 bg-popover/85 p-1 text-popover-foreground shadow-2xl backdrop-blur-2xl duration-150 fade-in-0 zoom-in-95"
		style={anchor.style}
		{@attach toBody}
		{@attach fitMenu(anchor)}
	>
		<div class="flex items-center gap-2.5 px-2 py-2">
			<LastFmIcon class="h-4 w-4 shrink-0" />
			<div class="min-w-0">
				<div class="text-sm font-medium leading-tight">Last.fm</div>
				<div class="truncate text-xs text-muted-foreground">Scrobbling as {username}</div>
			</div>
		</div>
		<div class="mx-1 my-1 h-px bg-border"></div>
		<button
			class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm text-destructive hover:bg-destructive/10"
			onclick={disconnect}
		>
			<HugeiconsIcon icon={HotspotOfflineIcon} class="h-4 w-4" /> Disconnect
		</button>
	</div>
{/if}
