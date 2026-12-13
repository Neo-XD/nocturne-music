<script lang="ts">
	import { onMount } from 'svelte';
	import { fade, fly } from 'svelte/transition';
	import { cubicOut } from 'svelte/easing';
	import { setMode, userPrefersMode } from 'mode-watcher';
	import * as api from '$lib/api';
	import { auth, prefs, setAppLayout, toast, ui, type AppLayoutMode } from '$lib/player.svelte';
	import { applyTheme, pushLook, theme, THEMES } from '$lib/theme.svelte';
	import logo from '$lib/assets/icon.png';
	import DiscordIcon from '$lib/components/DiscordIcon.svelte';
	import { Button } from '$lib/components/ui/button';
	import { Switch } from '$lib/components/ui/switch';

	const ONBOARDING_KEY = 'nocturne_onboarding_done';

	let step = $state<0 | 1 | 2>(0);
	let signingInYtm = $state(false);
	let discordEnabled = $state(false);
	let matchLinkedTheme = $state(false);
	let pairingCode = $state<string | null>(null);
	let pairingBusy = $state(false);

	const steps = [
		{ id: 0, label: 'Welcome' },
		{ id: 1, label: 'Appearance' },
		{ id: 2, label: 'Sync & Extras' }
	] as const;

	onMount(() => {
		(async () => {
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
			class="relative flex w-full max-w-[660px] flex-col overflow-hidden rounded-3xl border border-border/70 bg-card/88 shadow-[0_28px_90px_rgba(0,0,0,0.55)] backdrop-blur-2xl"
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
							onclick={() => (step = s.id)}
							class="flex cursor-pointer items-center gap-1.5 rounded-full px-2.5 py-1 text-[11px] font-medium transition-all duration-200 {step === s.id
								? 'bg-primary/15 text-primary'
								: s.id < step
									? 'text-foreground/80 hover:bg-muted/60'
									: 'text-muted-foreground/70 hover:bg-muted/40'}"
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
			<div class="relative min-h-[380px] px-7 py-6">
				{#key step}
					<div in:fly={{ x: 18, duration: 240, easing: cubicOut }} class="space-y-5">
						{#if step === 0}
							<div class="flex flex-col items-center text-center pt-4 space-y-4">
								<img src={logo} alt="Nocturne" class="size-16 rounded-2xl shadow-xl" />
								<div class="space-y-1.5 max-w-md">
									<h1 class="text-2xl font-bold tracking-tight">Welcome to Nocturne</h1>
									<p class="text-sm text-muted-foreground">
										Your fast, native desktop music player with synced & romanized lyrics, Hi-Res audio, and seamless PC ↔ Mobile Play Anywhere.
									</p>
								</div>
								<div class="w-full max-w-md rounded-2xl border border-border/60 bg-background/40 p-4 flex items-center justify-between gap-3 text-left">
									<div>
										<div class="text-sm font-semibold">YouTube Music Account</div>
										<div class="text-xs text-muted-foreground">
											{#if auth.account?.signedIn}
												Signed in as {auth.account.name ?? 'Google'}
											{:else}
												Sign in to access your playlists, liked songs, and recommendations (optional).
											{/if}
										</div>
									</div>
									{#if auth.account?.signedIn}
										<span class="rounded-full bg-emerald-500/15 px-2.5 py-1 text-xs font-semibold text-emerald-400">
											Connected
										</span>
									{:else}
										<Button size="sm" variant="outline" disabled={signingInYtm} onclick={signInYtm}>
											{signingInYtm ? 'Opening…' : 'Sign in'}
										</Button>
									{/if}
								</div>
							</div>
						{:else if step === 1}
							<div class="space-y-1">
								<h2 class="text-xl font-bold tracking-tight">Make it yours</h2>
								<p class="text-xs text-muted-foreground">
									Every change previews live behind this window.
								</p>
							</div>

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
					{#if step < 2}
						<Button variant="ghost" size="sm" onclick={finish}>Skip setup</Button>
						<Button size="sm" onclick={() => (step = (step + 1) as 0 | 1 | 2)}>Continue</Button>
					{:else}
						<Button size="sm" onclick={finish}>Start Listening</Button>
					{/if}
				</div>
			</div>
		</div>
	</div>
{/if}
