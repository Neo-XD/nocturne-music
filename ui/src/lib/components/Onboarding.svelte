<script lang="ts">
	import { onMount } from 'svelte';
	import { fade, fly } from 'svelte/transition';
	import { cubicOut } from 'svelte/easing';
	import { setMode, userPrefersMode } from 'mode-watcher';
	import * as api from '$lib/api';
	import {
		auth,
		prefs,
		setAppLayout,
		switchMusicSource,
		toast,
		ui,
		type AppLayoutMode
	} from '$lib/player.svelte';
	import { applyTheme, pushLook, theme, THEMES } from '$lib/theme.svelte';
	import logo from '$lib/assets/icon.png';
	import SpotifyIcon from '$lib/components/icons/SpotifyIcon.svelte';
	import DiscordIcon from '$lib/components/DiscordIcon.svelte';
	import { Button } from '$lib/components/ui/button';
	import { Switch } from '$lib/components/ui/switch';

	const ONBOARDING_KEY = 'nocturne_onboarding_done';

	let step = $state<0 | 1 | 2>(0);
	let chosenSource = $state<'ytm' | 'spotify' | null>(null);
	let signingInYtm = $state(false);
	let signingInSpotify = $state(false);
	let spotifyAuth = $state<api.SpotifyAuthStatus | null>(null);
	let discordEnabled = $state(false);
	let matchLinkedTheme = $state(false);
	let pairingCode = $state<string | null>(null);
	let pairingBusy = $state(false);
	let spotifyClientId = $state('');
	let signingInWebApi = $state(false);

	const steps = [
		{ id: 0, label: 'Source' },
		{ id: 1, label: 'Appearance' },
		{ id: 2, label: 'Sync & Extras' }
	] as const;

	onMount(() => {
		(async () => {
			spotifyAuth = await api.spotifyAuthStatus().catch(() => null);
			const s = await api.getSettings().catch(() => null);
			if (s) {
				discordEnabled = s.discord_rpc_enabled === 'true';
			}
			const ls = await api.linkState().catch(() => null);
			if (ls) {
				matchLinkedTheme = Boolean(ls.matchTheme);
				if (ls.pairing?.code) pairingCode = ls.pairing.code;
			}
		})();
	});

	async function pickSource(src: 'ytm' | 'spotify') {
		chosenSource = src;
		try {
			await switchMusicSource(src);
		} catch (e) {
			toast.error(String(e));
		}
	}

	async function signInYtm() {
		signingInYtm = true;
		try {
			await api.loginWebview();
		} catch (e) {
			toast.error(String(e));
		} finally {
			signingInYtm = false;
		}
	}

	async function signInSpotifyWeb() {
		if (!spotifyClientId.trim()) {
			toast.error('Paste your Spotify Developer App Client ID first');
			return;
		}
		signingInWebApi = true;
		try {
			await api.spotifySaveCredentials(spotifyClientId.trim());
			spotifyAuth = await api.spotifyPkceLogin();
			toast.success('Connected Spotify Web API!');
		} catch (e) {
			toast.error(String(e));
		} finally {
			signingInWebApi = false;
		}
	}

	async function signInSpotify() {
		signingInSpotify = true;
		try {
			await api.spotifyHybridLoginLibrespot();
			spotifyAuth = await api.spotifyAuthStatus().catch(() => spotifyAuth);
			toast.success('Signed in to Spotify Playback!');
		} catch (e) {
			toast.error(String(e));
		} finally {
			signingInSpotify = false;
		}
	}

	function pickMode(m: 'dark' | 'light' | 'system') {
		setMode(m);
		pushLook(true);
	}

	function pickLayout(layout: AppLayoutMode) {
		setAppLayout(layout);
	}

	async function toggleDiscord(on: boolean) {
		discordEnabled = on;
		try {
			await api.setSetting('discord_rpc_enabled', on ? 'true' : 'false');
		} catch (e) {
			toast.error(String(e));
		}
	}

	async function toggleMatchTheme(on: boolean) {
		matchLinkedTheme = on;
		try {
			await api.linkSetMatchTheme(on);
		} catch (e) {
			toast.error(String(e));
		}
	}

	async function startPairing() {
		pairingBusy = true;
		try {
			await api.linkStartPairing();
			const st = await api.linkState().catch(() => null);
			if (st?.pairing?.code) pairingCode = st.pairing.code;
			toast.info('Open Nocturne Mobile → Device Link and enter the code');
		} catch (e) {
			toast.error(String(e));
		} finally {
			pairingBusy = false;
		}
	}

	function finish() {
		try {
			localStorage.setItem(ONBOARDING_KEY, '1');
		} catch {}
		ui.onboardingOpen = false;
		toast.success('Welcome to Nocturne!');
	}
</script>

{#if ui.onboardingOpen}
	<div
		transition:fade={{ duration: 240 }}
		class="fixed inset-0 z-[120] flex items-center justify-center overflow-hidden bg-background/80 p-4 backdrop-blur-2xl select-none"
		role="dialog"
		aria-modal="true"
		aria-label="Welcome to Nocturne"
	>
		<!-- Ambient theme-reactive backdrop glow -->
		<div class="pointer-events-none absolute inset-0 overflow-hidden">
			<div
				class="absolute -top-32 left-1/2 h-[420px] w-[620px] -translate-x-1/2 rounded-full bg-primary/20 blur-[120px] transition-colors duration-500"
			></div>
			<div
				class="absolute -bottom-40 right-1/4 h-[340px] w-[480px] rounded-full bg-primary/12 blur-[110px] transition-colors duration-500"
			></div>
		</div>

		<div
			in:fly={{ y: 20, duration: 320, easing: cubicOut }}
			class="relative flex w-full max-w-[680px] flex-col overflow-hidden rounded-3xl border border-border/70 bg-card/88 shadow-[0_28px_90px_rgba(0,0,0,0.55)] backdrop-blur-2xl"
		>
			<!-- Top bar: Brand + step indicator -->
			<div class="flex items-center justify-between border-b border-border/50 px-6 py-4">
				<div class="flex items-center gap-2.5">
					<img src={logo} alt="Nocturne" class="size-7 rounded-lg object-contain" />
					<span class="text-sm font-semibold tracking-tight">Nocturne</span>
				</div>
				<div class="flex items-center gap-2">
					{#each steps as s (s.id)}
						<button
							type="button"
							disabled={s.id > 0 && !chosenSource}
							onclick={() => {
								if (s.id === 0 || chosenSource) step = s.id;
							}}
							class="flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[11px] font-medium transition-all duration-200 {step === s.id
								? 'bg-primary/15 text-primary'
								: s.id < step
									? 'text-foreground/80 hover:bg-muted/60 cursor-pointer'
									: 'text-muted-foreground/70'} {s.id > 0 && !chosenSource ? 'cursor-not-allowed opacity-50' : ''}"
						>
							<span
								class="inline-block size-1.5 rounded-full transition-all duration-200 {step === s.id
									? 'w-3.5 bg-primary'
									: s.id < step
										? 'bg-primary/70'
										: 'bg-muted-foreground/40'}"
							></span>
							{s.label}
						</button>
					{/each}
				</div>
			</div>

			<!-- Step content -->
			<div class="relative min-h-[390px] px-7 py-6">
				{#key step}
					<div in:fly={{ x: 18, duration: 240, easing: cubicOut }} class="space-y-5">
						{#if step === 0}
							<div class="space-y-1.5">
								<h1 class="text-2xl font-bold tracking-tight">Welcome to Nocturne</h1>
								<p class="text-sm text-muted-foreground">
									Choose your primary music source to get started. You can switch anytime from the Account Menu.
								</p>
							</div>

							<div class="grid grid-cols-1 gap-3.5 sm:grid-cols-2">
								<!-- YouTube Music card -->
								<div
									role="button"
									tabindex="0"
									onclick={() => pickSource('ytm')}
									onkeydown={(e) => (e.key === 'Enter' || e.key === ' ') && pickSource('ytm')}
									class="group flex cursor-pointer flex-col justify-between rounded-2xl border p-4 text-left transition-all duration-200 {chosenSource === 'ytm'
										? 'border-primary bg-primary/10 ring-1 ring-primary/40 shadow-md'
										: 'border-border/60 bg-background/40 hover:border-border hover:bg-muted/40'}"
								>
									<div class="space-y-2.5">
										<div class="flex items-center justify-between">
											<span class="flex size-10 items-center justify-center rounded-xl bg-rose-500/15 text-rose-500 font-bold text-base">
												▶
											</span>
											{#if chosenSource === 'ytm'}
												<span class="rounded-full bg-primary/20 px-2.5 py-0.5 text-[11px] font-semibold text-primary">
													Selected
												</span>
											{/if}
										</div>
										<div>
											<div class="text-base font-semibold">YouTube Music</div>
											<p class="mt-1 text-xs leading-relaxed text-muted-foreground">
												Full YouTube Music catalog, music videos, Romanized & synced lyrics, and Nocturne Play Anywhere.
											</p>
										</div>
									</div>
									<div class="mt-4 pt-3 border-t border-border/40 flex items-center justify-between">
										{#if auth.account?.signedIn}
											<span class="text-xs font-medium text-emerald-400">
												Signed in as {auth.account.name ?? 'Google'}
											</span>
										{:else}
											<span class="text-[11px] text-muted-foreground">Optional sign-in</span>
											<Button
												size="sm"
												variant="outline"
												class="h-7 text-xs"
												disabled={signingInYtm}
												onclick={(e: MouseEvent) => {
													e.stopPropagation();
													pickSource('ytm');
													signInYtm();
												}}
											>
												{signingInYtm ? 'Opening…' : 'Sign in'}
											</Button>
										{/if}
									</div>
								</div>

								<!-- Spotify card -->
								<div
									role="button"
									tabindex="0"
									onclick={() => pickSource('spotify')}
									onkeydown={(e) => (e.key === 'Enter' || e.key === ' ') && pickSource('spotify')}
									class="group flex cursor-pointer flex-col justify-between rounded-2xl border p-4 text-left transition-all duration-200 {chosenSource === 'spotify'
										? 'border-[#1DB954] bg-[#1DB954]/10 ring-1 ring-[#1DB954]/40 shadow-md'
										: 'border-border/60 bg-background/40 hover:border-border hover:bg-muted/40'}"
								>
									<div class="space-y-2.5">
										<div class="flex items-center justify-between">
											<span class="flex size-10 items-center justify-center rounded-xl bg-[#1DB954]/15 text-[#1DB954]">
												<SpotifyIcon class="size-5" />
											</span>
											{#if chosenSource === 'spotify'}
												<span class="rounded-full bg-[#1DB954]/20 px-2.5 py-0.5 text-[11px] font-semibold text-[#1DB954]">
													Selected
												</span>
											{/if}
										</div>
										<div>
											<div class="text-base font-semibold">Spotify</div>
											<p class="mt-1 text-xs leading-relaxed text-muted-foreground">
												Native in-process librespot 320 kbps + Soloist Lossless FLAC, Spotify Connect, and zero-quota playlists.
											</p>
										</div>
									</div>
									<div class="mt-4 pt-3 border-t border-border/40 flex items-center justify-between">
										{#if spotifyAuth?.loggedIn}
											<span class="text-xs font-medium text-[#1DB954]">
												Connected{spotifyAuth.displayName ? ` · ${spotifyAuth.displayName}` : ''}
											</span>
										{:else}
											<span class="text-[11px] text-muted-foreground">1-click Playback sign-in</span>
											<Button
												size="sm"
												variant="outline"
												class="h-7 text-xs"
												disabled={signingInSpotify}
												onclick={(e: MouseEvent) => {
													e.stopPropagation();
													pickSource('spotify');
													signInSpotify();
												}}
											>
												{signingInSpotify ? 'Waiting…' : 'Sign in'}
											</Button>
										{/if}
									</div>
								</div>
							</div>

							{#if chosenSource === 'spotify'}
								<!-- Spotifast verbatim 2-grant setup in Nocturne aesthetic -->
								<div
									in:fly={{ y: 8, duration: 200 }}
									class="rounded-2xl border border-[#1DB954]/30 bg-[#1DB954]/5 p-3.5 space-y-2.5"
								>
									<div class="flex items-center justify-between gap-2">
										<div class="text-xs font-semibold text-foreground">
											Optional: Personal Spotify Web API App
										</div>
										<button
											type="button"
											onclick={() => api.openExternal('https://developer.spotify.com/dashboard')}
											class="cursor-pointer text-[11px] font-medium text-[#1DB954] hover:underline"
										>
											Open Dashboard ↗
										</button>
									</div>
									<p class="text-[11px] leading-relaxed text-muted-foreground">
										1-click Playback sign-in above already gives you 320 kbps streaming, Connect, playlists, folders, and Liked Songs. Add a personal Client ID (redirect URI <code class="rounded bg-muted px-1 py-0.5 text-[10px]">http://127.0.0.1:8888/callback</code>) for full Spotify Search & Home.
									</p>
									<div class="flex items-center gap-2">
										<input
											type="text"
											bind:value={spotifyClientId}
											placeholder={spotifyAuth?.clientIdConfigured ? 'Client ID saved (enter new to replace)' : 'Paste Spotify Developer Client ID…'}
											class="h-8 flex-1 rounded-lg border border-border/60 bg-background/70 px-2.5 text-xs outline-none focus:border-[#1DB954]"
										/>
										<Button
											size="sm"
											variant="outline"
											class="h-8 text-xs"
											disabled={signingInWebApi || !spotifyClientId.trim()}
											onclick={signInSpotifyWeb}
										>
											{signingInWebApi ? 'Waiting…' : 'Sign in Web API'}
										</Button>
									</div>
								</div>
							{/if}
						{:else if step === 1}
							<div class="space-y-1">
								<h2 class="text-xl font-bold tracking-tight">Make it yours</h2>
								<p class="text-xs text-muted-foreground">
									Every change previews live behind this window.
								</p>
							</div>

							<!-- Layout picker -->
							<div class="space-y-2">
								<div class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
									App Layout
								</div>
								<div class="grid grid-cols-2 gap-2.5">
									{#each [
										{
											id: 'nocturne' as AppLayoutMode,
											name: 'Nocturne',
											desc: 'Fluid desktop layout with collapsible sidebars and docked player.'
										},
										{
											id: 'applemusic' as AppLayoutMode,
											name: 'Apple Music',
											desc: 'Frosted glass floating pill player and sleek translucent chrome.'
										}
									] as item (item.id)}
										<button
											type="button"
											onclick={() => pickLayout(item.id)}
											class="cursor-pointer rounded-xl border p-3 text-left transition-all duration-150 {prefs.appLayout === item.id
												? 'border-primary bg-primary/10 ring-1 ring-primary/35'
												: 'border-border/60 bg-background/40 hover:bg-muted/40'}"
										>
											<div class="text-sm font-semibold">{item.name}</div>
											<div class="mt-0.5 text-[11px] text-muted-foreground">{item.desc}</div>
										</button>
									{/each}
								</div>
							</div>

							<!-- Mode picker -->
							<div class="flex items-center justify-between gap-3">
								<span class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
									Theme Mode
								</span>
								<div class="grid grid-cols-3 gap-1 rounded-lg border border-border/60 bg-muted/40 p-1">
									{#each [
										{ id: 'dark', label: 'Dark' },
										{ id: 'light', label: 'Light' },
										{ id: 'system', label: 'System' }
									] as m (m.id)}
										<button
											type="button"
											onclick={() => pickMode(m.id as 'dark' | 'light' | 'system')}
											class="cursor-pointer rounded-md px-3 py-1 text-xs font-medium transition {userPrefersMode.current === m.id
												? 'bg-background text-foreground shadow-xs'
												: 'text-muted-foreground hover:text-foreground'}"
										>
											{m.label}
										</button>
									{/each}
								</div>
							</div>

							<!-- 9 Colour schemes -->
							<div class="space-y-2">
								<div class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
									Colour Scheme
								</div>
								<div class="grid grid-cols-3 gap-2">
									{#each THEMES as t (t.id)}
										<button
											type="button"
											onclick={() => applyTheme(t.id)}
											class="flex cursor-pointer items-center gap-2 rounded-xl border px-3 py-2 text-left text-xs font-medium transition-all duration-150 {theme.id === t.id
												? 'border-primary bg-primary/12 text-primary ring-1 ring-primary/35'
												: 'border-border/60 bg-background/40 text-foreground/85 hover:bg-muted/50'}"
										>
											<span
												class="size-3 shrink-0 rounded-full border border-white/20"
												style="background: {t.color}"
											></span>
											<span class="truncate">{t.label}</span>
										</button>
									{/each}
								</div>
							</div>
						{:else}
							<div class="space-y-1">
								<h2 class="text-xl font-bold tracking-tight">Sync & Extras</h2>
								<p class="text-xs text-muted-foreground">
									Connect your phone and optional integrations — everything here is optional.
								</p>
							</div>

							<div class="space-y-3">
								<!-- Device Link -->
								<div class="rounded-2xl border border-border/60 bg-background/40 p-4 space-y-3">
									<div class="flex items-center justify-between gap-3">
										<div>
											<div class="text-sm font-semibold">Nocturne Device Link (Play Anywhere)</div>
											<div class="text-xs text-muted-foreground">
												Pair Nocturne Mobile to hand off playback and sync themes across PC & phone.
											</div>
										</div>
										<Button size="sm" variant="outline" disabled={pairingBusy} onclick={startPairing}>
											{pairingBusy ? 'Starting…' : pairingCode ? 'Refresh Code' : 'Pair Phone'}
										</Button>
									</div>
									{#if pairingCode}
										<div class="flex items-center justify-between rounded-xl border border-primary/40 bg-primary/10 px-3.5 py-2">
											<span class="text-xs text-muted-foreground">Enter this code in Nocturne Mobile:</span>
											<span class="font-mono text-base font-bold tracking-[0.2em] text-primary">
												{pairingCode}
											</span>
										</div>
									{/if}
									<div class="flex items-center justify-between border-t border-border/40 pt-3">
										<div>
											<div class="text-xs font-medium">Match Linked Devices</div>
											<div class="text-[11px] text-muted-foreground">
												Sync colour scheme and Dark/Light mode automatically with paired phone.
											</div>
										</div>
										<Switch checked={matchLinkedTheme} onCheckedChange={toggleMatchTheme} />
									</div>
								</div>

								<!-- Discord RPC -->
								<div class="flex items-center justify-between rounded-2xl border border-border/60 bg-background/40 p-4">
									<div class="flex items-center gap-3">
										<span class="flex size-9 items-center justify-center rounded-xl bg-[#5865F2]/15 text-[#5865F2]">
											<DiscordIcon class="size-5" />
										</span>
										<div>
											<div class="text-sm font-semibold">Discord Rich Presence</div>
											<div class="text-xs text-muted-foreground">
												Show what you're listening to on your Discord profile.
											</div>
										</div>
									</div>
									<Switch checked={discordEnabled} onCheckedChange={toggleDiscord} />
								</div>
							</div>
						{/if}
					</div>
				{/key}
			</div>

			<!-- Footer actions -->
			<div class="flex items-center justify-between border-t border-border/50 bg-muted/20 px-6 py-4">
				<div>
					{#if step > 0}
						<Button variant="ghost" size="sm" onclick={() => (step = (step - 1) as 0 | 1 | 2)}>
							Back
						</Button>
					{/if}
				</div>
				<div class="flex items-center gap-2">
					{#if step > 0 && step < 2}
						<Button variant="ghost" size="sm" onclick={() => (step = 2)}>Skip</Button>
					{:else if step === 2}
						<Button variant="ghost" size="sm" onclick={finish}>Skip</Button>
					{/if}

					{#if step === 0}
						<Button size="sm" disabled={!chosenSource} onclick={() => (step = 1)}>
							{chosenSource ? 'Continue' : 'Select a source'}
						</Button>
					{:else if step === 1}
						<Button size="sm" onclick={() => (step = 2)}>Continue</Button>
					{:else}
						<Button size="sm" onclick={finish}>Start Listening</Button>
					{/if}
				</div>
			</div>
		</div>
	</div>
{/if}
