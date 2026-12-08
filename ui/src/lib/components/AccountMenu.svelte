<script lang="ts">
	// Account control for the titlebar (context/15) — moved out of the sidebar so sign-in lives in the
	// top bar. Supports multiple signed-in Google accounts and 1-click switching.
	import { HugeiconsIcon } from '@hugeicons/svelte';
	import {
		UserCircleIcon,
		Logout01Icon,
		ArrowDown01Icon,
		Add01Icon,
		Tick02Icon,
		Delete02Icon,
		Settings01Icon
	} from '@hugeicons/core-free-icons';
	import { Button } from '$lib/components/ui/button';
	import * as api from '$lib/api';
	import type { SavedAccount } from '$lib/api';
	import { auth, openChannelPicker, switchMusicSource, toast, ui } from '$lib/player.svelte';
	import { thumb } from '$lib/thumb';
	import { anchorMenu, fitMenu, NO_ANCHOR, toBody } from '$lib/menu';

	let menuOpen = $state(false);
	let anchor = $state(NO_ANCHOR);
	let savedAccounts = $state<SavedAccount[]>([]);
	let loadingAccounts = $state(false);
	let spotifyRunning = $derived(ui.musicSource === 'spotify');
	let switchingMode = $state(false);
	let spotifyAuth = $state<api.SpotifyAuthStatus | null>(null);

	const ytmSignedIn = $derived(Boolean(auth.account?.signedIn));
	const spotifySignedIn = $derived(Boolean(spotifyAuth?.loggedIn));
	const showSpotifyProfile = $derived(
		spotifySignedIn && (!ytmSignedIn || ui.musicSource === 'spotify')
	);
	const displayAvatar = $derived(
		showSpotifyProfile ? spotifyAuth?.avatarUrl : auth.account?.signedIn ? auth.account.thumbnail : null
	);
	const displayName = $derived(
		showSpotifyProfile
			? (spotifyAuth?.displayName ?? 'Spotify')
			: ytmSignedIn
				? (auth.account?.name ?? 'Account')
				: 'Sign in'
	);

	$effect(() => {
		// Keep top-bar Spotify profile in sync on boot and across mode/auth changes.
		void ui.musicSource;
		void ui.epoch;
		api.spotifyAuthStatus()
			.then((st) => {
				spotifyAuth = st;
			})
			.catch(() => {});
	});

	async function loadSpotifyMode() {
		try {
			ui.musicSource = await api.getMusicSource();
			spotifyAuth = await api.spotifyAuthStatus();
		} catch {
			// Keep current mode if backend is briefly unavailable.
		}
	}

	async function setAppMode(target: 'ytm' | 'spotify') {
		if (switchingMode) return;
		if (target === ui.musicSource) return;
		switchingMode = true;
		try {
			await switchMusicSource(target);
			if (target === 'spotify') {
				const authSt = await api.spotifyAuthStatus().catch(() => null);
				if (authSt && !authSt.loggedIn) {
					toast.info('Switched to Spotify Mode — connect your Spotify account in Settings');
					menuOpen = false;
					ui.settingsOpen = true;
				} else {
					toast.success('Switched to Spotify Mode (Play Anywhere paused; using Spotify Connect)');
				}
			} else {
				toast.info('Switched to YouTube Music Mode');
			}
		} catch (e) {
			toast.error(`Failed to switch mode: ${e}`);
		} finally {
			switchingMode = false;
		}
	}

	async function loadAccounts() {
		try {
			loadingAccounts = true;
			savedAccounts = await api.getSavedAccounts();
		} catch {
			savedAccounts = [];
		} finally {
			loadingAccounts = false;
		}
	}

	// Right-anchored under the trigger, like the Last.fm menu next to it.
	function openMenu(e: MouseEvent) {
		anchor = anchorMenu(e, { align: 'right' });
		menuOpen = !menuOpen;
		if (menuOpen) {
			loadAccounts();
			loadSpotifyMode();
		}
	}

	// Sign-in/out state arrives via the `auth-changed` event (player.svelte.ts), which also reloads
	// the library and remounts the page — nothing to assign here.
	async function doSignOut() {
		menuOpen = false;
		await api.signOut();
	}

	function signInGoogle() {
		api.loginWebview(); // native sign-in window takes over; result arrives via auth-changed
		menuOpen = false;
	}

	function switchChannel() {
		menuOpen = false;
		openChannelPicker();
	}

	async function switchAccount(id: string) {
		try {
			menuOpen = false;
			toast.info('Switching account...');
			await api.switchSavedAccount(id);
			toast.success('Switched account');
		} catch (e) {
			toast.error(`Could not switch account: ${e}`);
		}
	}

	async function removeAccount(e: MouseEvent, id: string) {
		e.stopPropagation();
		try {
			await api.removeSavedAccount(id);
			savedAccounts = savedAccounts.filter((a) => a.id !== id);
			toast.info('Account removed');
		} catch (e) {
			toast.error(`Could not remove account: ${e}`);
		}
	}
</script>

<button
	onclick={openMenu}
	title={displayName}
	aria-expanded={menuOpen}
	class="flex h-full cursor-pointer items-center gap-2 px-2.5 text-xs transition-colors hover:bg-muted aria-expanded:bg-muted"
>
	{#if displayAvatar}
		<!-- max-width:none defeats Tailwind Preflight's `img{max-width:100%}`, which in a tight box
		     clamps width to the content-box while height stays fixed → a vertical oval. Inline so it's
		     immune to Preflight and to stale dev CSS. -->
		<img
			src={showSpotifyProfile ? displayAvatar : thumb(displayAvatar, 64)}
			alt=""
			style="width:1.25rem;height:1.25rem;max-width:none"
			class="shrink-0 rounded-full object-cover ring-1 ring-border"
		/>
	{:else}
		<HugeiconsIcon icon={UserCircleIcon} class="h-5 w-5 shrink-0 text-muted-foreground" />
	{/if}
	<span class="hidden max-w-28 truncate font-medium lg:block">
		{displayName}
	</span>
	<HugeiconsIcon
		icon={ArrowDown01Icon}
		class="hidden h-3.5 w-3.5 shrink-0 text-muted-foreground transition-transform duration-200 lg:block {menuOpen
			? 'rotate-180'
			: ''}"
	/>
</button>

{#if menuOpen}
	<button
		class="fixed inset-0 z-40 cursor-default"
		onclick={() => (menuOpen = false)}
		aria-label="Close menu"
		{@attach toBody}
	></button>
	<div
		class="fixed z-50 w-80 animate-in rounded-xl border border-border/80 bg-popover/90 p-4 text-popover-foreground shadow-2xl backdrop-blur-2xl duration-150 fade-in-0 zoom-in-95"
		style={anchor.style}
		{@attach toBody}
		{@attach fitMenu(anchor)}
	>
		<div class="mb-3">
			<div class="mb-1.5 flex items-center justify-between">
				<span class="text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">App Mode</span>
				<span class="text-[10px] text-muted-foreground/80">
					{spotifyRunning ? 'Spotify Connect · Experimental' : 'YouTube Music'}
				</span>
			</div>
			<div class="grid {ytmSignedIn || !spotifySignedIn ? 'grid-cols-2' : 'grid-cols-1'} gap-1 rounded-lg border border-border/60 bg-muted/40 p-1">
				{#if ytmSignedIn || !spotifySignedIn}
					<button
						type="button"
						disabled={switchingMode}
						onclick={() => setAppMode('ytm')}
						class="cursor-pointer rounded-md px-2 py-1.5 text-xs font-medium transition {!spotifyRunning
							? 'bg-background text-foreground shadow-xs'
							: 'text-muted-foreground hover:text-foreground'}"
					>
						YouTube Music
					</button>
				{/if}
				<button
					type="button"
					disabled={switchingMode}
					onclick={() => setAppMode('spotify')}
					class="cursor-pointer rounded-md px-2 py-1.5 text-xs font-medium transition {spotifyRunning
						? 'bg-[#1DB954]/20 text-[#1DB954] shadow-xs'
						: 'text-muted-foreground hover:text-foreground'}"
				>
					Spotify <span class="text-[9px] opacity-80">Exp</span>
				</button>
			</div>
		</div>
		<div class="mb-3 h-px bg-border/60"></div>

		{#if savedAccounts.length > 0}
			<div class="mb-2 flex items-center justify-between">
				<span class="text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">Google Accounts</span>
				<span class="text-[10px] text-muted-foreground/80">{savedAccounts.length} saved</span>
			</div>
			<div class="mb-3 flex max-h-56 flex-col gap-1.5 overflow-y-auto pr-1">
				{#each savedAccounts as acc (acc.id)}
					<div
						role="button"
						tabindex="0"
						class="group flex cursor-pointer items-center justify-between rounded-lg border p-2 text-left transition {acc.isActive
							? 'border-primary/50 bg-primary/10'
							: 'border-border/60 hover:bg-muted/70'}"
						onclick={() => {
							if (!acc.isActive) switchAccount(acc.id);
						}}
						onkeydown={(e) => {
							if (e.key === 'Enter' && !acc.isActive) switchAccount(acc.id);
						}}
					>
						<div class="flex min-w-0 items-center gap-2.5">
							{#if acc.thumbnail}
								<img
									src={thumb(acc.thumbnail, 48)}
									alt=""
									class="size-8 shrink-0 rounded-full object-cover ring-1 ring-border"
								/>
							{:else}
								<div class="flex size-8 shrink-0 items-center justify-center rounded-full bg-muted text-muted-foreground">
									<HugeiconsIcon icon={UserCircleIcon} class="size-5" />
								</div>
							{/if}
							<div class="min-w-0">
								<div class="flex items-center gap-1.5">
									<span class="truncate text-xs font-semibold">{acc.name ?? 'Account'}</span>
									{#if acc.isActive}
										<span class="rounded bg-primary/20 px-1 py-0.2 text-[9px] font-medium text-primary">Active</span>
									{/if}
								</div>
								{#if acc.email || acc.handle}
									<p class="truncate text-[11px] text-muted-foreground">{acc.email ?? acc.handle}</p>
								{/if}
							</div>
						</div>
						<div class="flex items-center gap-1">
							{#if acc.isActive}
								<HugeiconsIcon icon={Tick02Icon} class="size-4 text-primary" />
							{/if}
							<button
								type="button"
								class="opacity-0 group-hover:opacity-100 p-1 text-muted-foreground hover:text-destructive transition rounded"
								title="Remove account"
								onclick={(e) => removeAccount(e, acc.id)}
							>
								<HugeiconsIcon icon={Delete02Icon} class="size-3.5" />
							</button>
						</div>
					</div>
				{/each}
			</div>

			<Button variant="outline" size="sm" class="mb-2 w-full gap-2" onclick={signInGoogle}>
				<HugeiconsIcon icon={Add01Icon} class="h-4 w-4" />
				Add another Google account
			</Button>

			{#if auth.account?.signedIn}
				<Button variant="outline" size="sm" class="mb-2 w-full gap-2" onclick={switchChannel}>
					<HugeiconsIcon icon={UserCircleIcon} class="h-4 w-4" />
					Switch channel
				</Button>
				<Button variant="outline" size="sm" class="w-full gap-2 text-destructive hover:text-destructive" onclick={doSignOut}>
					<HugeiconsIcon icon={Logout01Icon} class="h-4 w-4" />
					Sign out
				</Button>
			{/if}
		{:else if auth.account?.signedIn}
			<div class="mb-3">
				<div class="truncate text-sm font-medium">{auth.account.name ?? 'Account'}</div>
				{#if auth.account.handle || auth.account.email}
					<div class="truncate text-xs text-muted-foreground">
						{auth.account.handle ?? auth.account.email}
					</div>
				{/if}
			</div>
			<Button variant="outline" size="sm" class="mb-2 w-full gap-2" onclick={signInGoogle}>
				<HugeiconsIcon icon={Add01Icon} class="h-4 w-4" />
				Add another Google account
			</Button>
			<Button variant="outline" size="sm" class="mb-2 w-full gap-2" onclick={switchChannel}>
				<HugeiconsIcon icon={UserCircleIcon} class="h-4 w-4" />
				Switch channel
			</Button>
			<Button variant="outline" size="sm" class="w-full gap-2 text-destructive hover:text-destructive" onclick={doSignOut}>
				<HugeiconsIcon icon={Logout01Icon} class="h-4 w-4" />
				Sign out
			</Button>
		{:else}
			<p class="text-sm font-medium">Sign in</p>
			<p class="mt-1 text-xs text-muted-foreground">
				Sign in with your Google account to reach your YouTube Music library and playlists.
			</p>
			<Button class="mt-3 w-full" onclick={signInGoogle}>Sign in with Google</Button>
		{/if}

		<div class="my-2 h-px bg-border/60"></div>
		<Button
			variant="ghost"
			size="sm"
			class="w-full justify-start gap-2 text-foreground/80 hover:text-foreground cursor-pointer"
			onclick={() => {
				menuOpen = false;
				ui.settingsOpen = true;
			}}
		>
			<HugeiconsIcon icon={Settings01Icon} class="h-4 w-4" />
			<span>Settings</span>
			<span class="ml-auto text-[10px] text-muted-foreground">Ctrl+;</span>
		</Button>
	</div>
{/if}
