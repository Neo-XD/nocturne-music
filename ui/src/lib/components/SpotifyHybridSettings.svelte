<script lang="ts">
	import { onMount } from 'svelte';
	import { open } from '@tauri-apps/plugin-dialog';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import * as api from '$lib/api';
	import { toast } from '$lib/player.svelte';

	let config = $state<api.SpotifyHybridConfig>({
		mode: 'hybrid',
		deviceName: 'Nocturne PC',
		soloistPath: null,
		librespotPath: null,
		soloistApiKey: ''
	});
	let status = $state<api.SpotifyHybridStatus | null>(null);
	let busy = $state(false);
	let pairing = $state(false);
	let loggingInLibrespot = $state(false);
	let downloading = $state(false);
	let showAdvanced = $state(false);
	let authStatus = $state<api.SpotifyAuthStatus | null>(null);
	let clientId = $state('');
	let loggingIn = $state(false);
	let connectDevices = $state<api.SpotifyConnectDevice[]>([]);
	let loadingDevices = $state(false);

	onMount(() => {
		let unlisten: (() => void) | null = null;
		(async () => {
			try {
				config = await api.spotifyHybridGetConfig();
				status = await api.spotifyHybridRefresh();
				authStatus = await api.spotifyAuthStatus();
				if (authStatus?.loggedIn) {
					connectDevices = await api.spotifyConnectDevices().catch(() => []);
				}
				unlisten = await api.onSpotifyHybridState((s) => {
					status = s;
				});
			} catch (e) {
				toast(String(e));
			}
		})();
		return () => {
			unlisten?.();
		};
	});

	async function saveSpotifyClientId() {
		try {
			authStatus = await api.spotifySaveCredentials(clientId);
			toast.success('Spotify Client ID saved');
		} catch (e) {
			toast.error(String(e));
		}
	}

	async function signInSpotifyPkce() {
		loggingIn = true;
		try {
			if (clientId.trim()) {
				authStatus = await api.spotifySaveCredentials(clientId);
			}
			authStatus = await api.spotifyPkceLogin();
			connectDevices = await api.spotifyConnectDevices().catch(() => []);
			toast.success(`Signed in to Spotify${authStatus.displayName ? ` as ${authStatus.displayName}` : ''}`);
		} catch (e) {
			toast.error(String(e));
		} finally {
			loggingIn = false;
		}
	}

	async function signOutSpotify() {
		authStatus = await api.spotifyLogout();
		connectDevices = [];
		toast.info('Signed out of Spotify');
	}

	async function refreshConnectDevices() {
		loadingDevices = true;
		try {
			connectDevices = await api.spotifyConnectDevices();
		} catch (e) {
			toast.error(String(e));
		} finally {
			loadingDevices = false;
		}
	}

	async function transferToDevice(deviceId: string, name: string) {
		try {
			await api.spotifyTransferPlayback(deviceId, true);
			connectDevices = await api.spotifyConnectDevices().catch(() => connectDevices);
			toast.success(`Transferred Spotify playback to ${name}`);
		} catch (e) {
			toast.error(String(e));
		}
	}

	async function save() {
		busy = true;
		try {
			status = await api.spotifyHybridSaveConfig({
				...config,
				soloistPath: config.soloistPath?.trim() || null,
				librespotPath: config.librespotPath?.trim() || null
			});
			toast('Spotify settings saved');
		} catch (e) {
			toast(String(e));
		} finally {
			busy = false;
		}
	}

	async function browseBinary(which: 'soloist' | 'librespot') {
		const picked = await open({
			multiple: false,
			directory: false,
			title: which === 'soloist' ? 'Select Spotify Soloist executable' : 'Select librespot executable'
		});
		if (typeof picked === 'string' && picked) {
			if (which === 'soloist') config.soloistPath = picked;
			else config.librespotPath = picked;
			await save();
		}
	}

	async function toggleEngine() {
		busy = true;
		try {
			if (status?.running) {
				await api.spotifyHybridStop();
				status = await api.spotifyHybridStatus();
				toast('Spotify engine stopped');
			} else {
				status = await api.spotifyHybridSaveConfig({
					...config,
					soloistPath: config.soloistPath?.trim() || null,
					librespotPath: config.librespotPath?.trim() || null
				});
				status = await api.spotifyHybridStart();
				toast(`Spotify engine started (${status.activeBackend})`);
			}
		} catch (e) {
			toast(String(e));
		} finally {
			busy = false;
		}
	}

	async function loginLibrespot() {
		loggingInLibrespot = true;
		try {
			status = await api.spotifyHybridLoginLibrespot();
			toast.success('Built-in librespot engine signed in and connected!');
		} catch (e) {
			toast.error(String(e));
		} finally {
			loggingInLibrespot = false;
		}
	}

	async function pairSoloist() {
		pairing = true;
		try {
			await api.spotifyHybridSaveConfig({
				...config,
				soloistPath: config.soloistPath?.trim() || null,
				librespotPath: config.librespotPath?.trim() || null
			});
			const msg = await api.spotifyHybridPairSoloist();
			toast(msg);
		} catch (e) {
			toast(String(e));
		} finally {
			pairing = false;
		}
	}

	async function downloadSoloist() {
		downloading = true;
		try {
			status = await api.spotifyHybridDownloadSoloist();
			config = await api.spotifyHybridGetConfig();
			toast('Downloaded latest Spotify Soloist build!');
		} catch (e) {
			toast(String(e));
		} finally {
			downloading = false;
		}
	}

	async function openSpotifyDashboard() {
		try {
			await api.openExternal('https://developer.spotify.com/dashboard');
		} catch {
			window.open('https://developer.spotify.com/dashboard', '_blank');
		}
	}

	async function sendCmd(command: string, extra: Record<string, unknown> = {}) {
		try {
			await api.spotifyHybridCommand({ type: 'command', command, ...extra });
		} catch (e) {
			toast(String(e));
		}
	}
</script>

<div class="space-y-5">
	<div class="rounded-xl border border-amber-500/35 bg-amber-500/10 px-3.5 py-2.5 text-xs text-amber-300">
		<span class="font-semibold uppercase tracking-wide">Experimental</span> — Spotify Mode is still experimental and may interfere with Nocturne Sync / Play Anywhere while active.
	</div>

	<!-- Spotify Account (PKCE OAuth + Connect Devices) -->
	<section class="space-y-2.5 rounded-xl border border-border/60 bg-muted/20 p-3.5">
		<div class="flex items-center justify-between">
			<h3 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
				Spotify Account & Connect
			</h3>
			{#if authStatus?.loggedIn}
				<span class="text-xs font-medium text-[#1DB954]">
					Connected{authStatus.displayName ? ` · ${authStatus.displayName}` : ''}
				</span>
			{:else}
				<span class="text-xs text-muted-foreground">Not signed in</span>
			{/if}
		</div>
		<p class="text-xs text-muted-foreground">
			Register a free app in the Spotify Developer Dashboard with redirect URI
			<code class="rounded bg-muted px-1 py-0.5 text-[11px]">http://127.0.0.1:8888/callback</code>
			and paste its Client ID below for Spotify Home, Search, Library, and Connect devices.
		</p>
		<div class="flex items-center gap-2">
			<Input
				bind:value={clientId}
				placeholder={authStatus?.clientIdConfigured ? 'Client ID saved (enter new to replace)' : 'Spotify Developer App Client ID'}
				class="h-8 flex-1 text-xs"
			/>
			<Button variant="outline" size="sm" onclick={saveSpotifyClientId} disabled={!clientId.trim()}>
				Save
			</Button>
			<Button variant="outline" size="sm" onclick={openSpotifyDashboard}>Dashboard</Button>
		</div>
		<div class="flex flex-wrap items-center gap-2">
			{#if authStatus?.loggedIn}
				<Button variant="outline" size="sm" onclick={refreshConnectDevices} disabled={loadingDevices}>
					{loadingDevices ? 'Refreshing…' : 'Refresh Connect Devices'}
				</Button>
				<Button variant="ghost" size="sm" onclick={signOutSpotify}>Sign out</Button>
			{:else}
				<Button size="sm" onclick={signInSpotifyPkce} disabled={loggingIn}>
					{loggingIn ? 'Waiting for browser sign-in…' : 'Sign in with Spotify'}
				</Button>
			{/if}
		</div>
		{#if connectDevices.length > 0}
			<div class="space-y-1 pt-1">
				<div class="text-[11px] font-medium text-muted-foreground">Spotify Connect Devices</div>
				{#each connectDevices as dev (dev.id)}
					<div class="flex items-center justify-between rounded-lg border border-border/50 bg-background/60 px-2.5 py-1.5 text-xs">
						<span class="truncate">
							{dev.name} <span class="text-muted-foreground">({dev.deviceType})</span>
						</span>
						{#if dev.isActive}
							<span class="text-[11px] font-semibold text-[#1DB954]">Active</span>
						{:else}
							<Button variant="ghost" size="sm" class="h-6 px-2 text-xs" onclick={() => transferToDevice(dev.id, dev.name)}>
								Transfer
							</Button>
						{/if}
					</div>
				{/each}
			</div>
		{/if}
	</section>

	<!-- Guided 3-step setup card -->
	<section class="space-y-2.5">
		<div class="flex items-center justify-between">
			<h3 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
				Spotify Lossless Setup (Soloist)
			</h3>
			{#if status?.soloistDaysLeft != null}
				<span
					class="rounded-full px-2.5 py-0.5 text-[11px] font-semibold {status.soloistDaysLeft <= 7
						? 'bg-destructive/15 text-destructive'
						: status.soloistDaysLeft <= 21
							? 'bg-amber-500/15 text-amber-400'
							: 'bg-emerald-500/15 text-emerald-400'}"
				>
					{status.soloistDaysLeft === 0
						? 'Build expired — update needed'
						: `${status.soloistDaysLeft} days left until next build`}
				</span>
			{/if}
		</div>

		<div class="rounded-xl border border-border/60 bg-card/50 p-4 space-y-4">
			<!-- Step 1: Fetch Soloist -->
			<div class="flex flex-wrap items-center justify-between gap-3">
				<div>
					<div class="text-sm font-semibold">1. Official Soloist Binary</div>
					<div class="text-xs text-muted-foreground">
						{status?.soloistDetected
							? 'Installed from Spotify CDN (up to 24-bit/44.1 kHz Lossless FLAC)'
							: 'One-click download from Spotify CDN — required for Lossless playback'}
					</div>
				</div>
				<Button
					size="sm"
					variant={status?.soloistDetected ? 'outline' : 'default'}
					disabled={downloading}
					onclick={downloadSoloist}
				>
					{downloading ? 'Downloading…' : status?.soloistDetected ? 'Update Build' : 'Download Soloist'}
				</Button>
			</div>

			<!-- Step 2: Add Soloist Key -->
			<div class="space-y-2 border-t border-border/40 pt-3">
				<div class="flex flex-wrap items-center justify-between gap-2">
					<div>
						<div class="text-sm font-semibold">2. Soloist API Key</div>
						<div class="text-xs text-muted-foreground">
							{status?.soloistKeyConfigured
								? 'Key saved locally — ready to pair and stream.'
								: 'Paste your Soloist key from Spotify Developer Dashboard.'}
						</div>
					</div>
					<Button size="sm" variant="ghost" onclick={openSpotifyDashboard}>
						Get Key ↗
					</Button>
				</div>
				<div class="flex gap-2">
					<Input
						bind:value={config.soloistApiKey}
						type="password"
						placeholder="Paste your Soloist API key here…"
					/>
					<Button size="sm" variant="secondary" disabled={busy} onclick={save}>Save Key</Button>
				</div>
			</div>

			<!-- Step 3: Pair & Start -->
			<div class="flex flex-wrap items-center justify-between gap-3 border-t border-border/40 pt-3">
				<div>
					<div class="text-sm font-semibold">
						3. {status?.running
							? `Running (${status.activeBackend === 'soloist' ? 'Soloist Lossless' : 'Built-in librespot 320 kbps'})`
							: 'Pair & Start Engine'}
					</div>
					<div class="text-xs text-muted-foreground">
						{status?.qualityTier ?? 'Offline'}
						{#if status?.soloistPaired}
							• Soloist paired (credentials saved)
						{/if}
						{#if status?.librespotPaired}
							• Built-in librespot signed in
						{/if}
						{#if status?.wsConnected && status?.wsPort}
							• Live WS connected (127.0.0.1:{status.wsPort})
						{/if}
					</div>
				</div>
				<div class="flex flex-wrap items-center gap-2">
					<Button size="sm" variant="outline" disabled={loggingInLibrespot || busy} onclick={loginLibrespot}>
						{loggingInLibrespot ? 'Signing in…' : status?.librespotPaired ? 'Re-auth Built-in' : 'Sign in Built-in Engine'}
					</Button>
					<Button size="sm" variant="outline" disabled={pairing || busy} onclick={pairSoloist}>
						{pairing ? 'Pairing…' : status?.soloistPaired ? 'Re-pair Soloist' : 'Pair Soloist'}
					</Button>
					<Button
						size="sm"
						variant={status?.running ? 'destructive' : 'default'}
						disabled={busy}
						onclick={toggleEngine}
					>
						{status?.running ? 'Stop' : 'Start Engine'}
					</Button>
				</div>
			</div>

			{#if status?.expiredBinary}
				<div class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive">
					<span>Soloist build expired (exit code 10). Click Update to fetch the latest 90-day build.</span>
					<Button size="sm" variant="destructive" disabled={downloading} onclick={downloadSoloist}>
						{downloading ? 'Downloading…' : 'Update Soloist'}
					</Button>
				</div>
			{:else if status?.lastError}
				<div class="rounded-lg border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive">
					{status.lastError}
				</div>
			{/if}

			{#if status?.wsConnected}
				<div class="rounded-lg border border-border/50 bg-background/40 p-3 space-y-2">
					{#if status.track}
						<div class="min-w-0">
							<div class="truncate text-sm font-medium">{status.track.title || 'Spotify Track'}</div>
							<div class="truncate text-xs text-muted-foreground">
								{status.track.artist} • {status.track.qualityLabel}
							</div>
						</div>
					{/if}
					<div class="flex flex-wrap items-center gap-2">
						<Button size="sm" variant="secondary" onclick={() => sendCmd('skip_prev')}>Prev</Button>
						<Button
							size="sm"
							variant="secondary"
							onclick={() => sendCmd(status?.track?.isPlaying ? 'pause' : 'play')}
						>
							{status?.track?.isPlaying ? 'Pause' : 'Play'}
						</Button>
						<Button size="sm" variant="secondary" onclick={() => sendCmd('skip_next')}>Next</Button>
						<Button
							size="sm"
							variant="outline"
							onclick={() => sendCmd('set_shuffle', { enabled: !status?.shuffle })}
						>
							Shuffle: {status?.shuffle ? 'On' : 'Off'}
						</Button>
					</div>
				</div>
			{/if}
		</div>
	</section>

	<!-- Engine Mode -->
	<section class="space-y-2.5">
		<h3 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
			Engine Priority
		</h3>
		<div class="grid grid-cols-1 gap-2 sm:grid-cols-3">
			{#each [
				{ id: 'hybrid', title: 'Hybrid (Recommended)', desc: 'Soloist Lossless when installed, librespot 320 kbps fallback' },
				{ id: 'soloist_only', title: 'Soloist Lossless', desc: 'Up to 24-bit/44.1 kHz FLAC + native Spotify history' },
				{ id: 'librespot_only', title: 'librespot 320 kbps', desc: 'Ogg Vorbis 320 kbps receiver' }
			] as opt}
				<button
					type="button"
					class="rounded-xl border p-3 text-left transition {config.mode === opt.id
						? 'border-primary bg-primary/10'
						: 'border-border/60 bg-card/40 hover:bg-card/70'}"
					onclick={() => {
						config.mode = opt.id as api.SpotifyEngineMode;
						save();
					}}
				>
					<div class="text-xs font-semibold">{opt.title}</div>
					<div class="mt-1 text-[11px] text-muted-foreground">{opt.desc}</div>
				</button>
			{/each}
		</div>
	</section>

	<!-- Collapsible Advanced Settings -->
	<section class="space-y-2">
		<button
			type="button"
			class="text-xs font-medium text-muted-foreground hover:text-foreground transition"
			onclick={() => (showAdvanced = !showAdvanced)}
		>
			{showAdvanced ? '▾ Hide advanced binary & device settings' : '▸ Advanced binary paths & device name'}
		</button>

		{#if showAdvanced}
			<div class="rounded-xl border border-border/60 bg-card/50 p-4 space-y-3">
				<label class="space-y-1 block">
					<span class="text-xs font-medium">Connect Device Name</span>
					<Input bind:value={config.deviceName} placeholder="Nocturne PC" />
				</label>

				<div class="space-y-1.5">
					<div class="flex items-center justify-between text-xs">
						<span class="font-medium">Soloist Binary Path</span>
						<span class={status?.soloistDetected ? 'text-emerald-400' : 'text-muted-foreground'}>
							{status?.soloistDetected ? 'Detected' : 'Not found'}
						</span>
					</div>
					<div class="flex gap-2">
						<Input
							value={config.soloistPath ?? ''}
							oninput={(e) => (config.soloistPath = (e.currentTarget as HTMLInputElement).value)}
							placeholder={status?.soloistDetected ?? 'Auto-detected'}
						/>
						<Button size="sm" variant="outline" onclick={() => browseBinary('soloist')}>Browse</Button>
					</div>
				</div>

				<div class="space-y-1.5">
					<div class="flex items-center justify-between text-xs">
						<span class="font-medium">librespot Binary Path (320 kbps fallback)</span>
						<span class={status?.librespotDetected ? 'text-emerald-400' : 'text-muted-foreground'}>
							{status?.librespotDetected ? 'Detected' : 'Not found'}
						</span>
					</div>
					<div class="flex gap-2">
						<Input
							value={config.librespotPath ?? ''}
							oninput={(e) => (config.librespotPath = (e.currentTarget as HTMLInputElement).value)}
							placeholder={status?.librespotDetected ?? 'Auto-detected on PATH or pick librespot.exe'}
						/>
						<Button size="sm" variant="outline" onclick={() => browseBinary('librespot')}>Browse</Button>
					</div>
				</div>

				<div class="flex justify-end gap-2 pt-1">
					<Button
						size="sm"
						variant="ghost"
						onclick={async () => {
							status = await api.spotifyHybridRefresh();
							toast('Refreshed binary detection');
						}}
					>
						Re-scan
					</Button>
					<Button size="sm" disabled={busy} onclick={save}>Save</Button>
				</div>
			</div>
		{/if}
	</section>
</div>
