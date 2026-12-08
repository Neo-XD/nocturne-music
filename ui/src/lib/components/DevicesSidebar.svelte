<script lang="ts">
	import { onMount, onDestroy } from 'svelte';
	import { HugeiconsIcon } from '@hugeicons/svelte';
	import {
		Cancel01Icon,
		SmartPhone01Icon,
		CheckmarkCircle02Icon,
		RefreshIcon,
		VolumeHighIcon
	} from '@hugeicons/core-free-icons';
	import SpeakerIcon from './SpeakerIcon.svelte';
	import { Button } from '$lib/components/ui/button';
	import * as api from '$lib/api';
	import type { AudioDeviceInfo, SpotifyConnectDevice } from '$lib/api';
	import { link, applyLinkState } from '$lib/link.svelte';
	import { prefs, toast, ui } from '$lib/player.svelte';

	let {
		onClose
	}: {
		onClose: () => void;
	} = $props();

	let audioInfo = $state<AudioDeviceInfo | null>(null);
	let loadingAudio = $state(true);
	let spotifyLoggedIn = $state(false);
	let spotifyDevices = $state<SpotifyConnectDevice[]>([]);
	let loadingSpotify = $state(false);
	let syncingRemote = $state(false);
	let transferringId = $state<string | null>(null);
	let localDeviceName = $state('Nocturne PC');
	let pollTimer: any;

	function isThisPc(name: string): boolean {
		return name.trim().toLowerCase() === localDeviceName.trim().toLowerCase();
	}

	async function syncRemotePlayback() {
		if (syncingRemote) return;
		syncingRemote = true;
		try {
			const synced = await api.spotifySyncRemotePlayback();
			if (synced) {
				toast.success(`Synced: ${synced}`);
			} else {
				toast.info('Nothing currently playing on other Spotify devices');
			}
			await fetchSpotifyDevices();
		} catch (e) {
			toast.error(`Sync failed: ${e}`);
		} finally {
			syncingRemote = false;
		}
	}

	async function fetchStatus() {
		try {
			const s = await api.linkState();
			applyLinkState(s);
		} catch (e) {
			console.error('Failed to get device link status', e);
		}
	}

	async function fetchSpotifyDevices(showSpinner = false) {
		try {
			const auth = await api.spotifyAuthStatus();
			spotifyLoggedIn = auth.loggedIn;
			if (!auth.loggedIn) {
				spotifyDevices = [];
				return;
			}
			if (showSpinner) loadingSpotify = true;
			spotifyDevices = await api.spotifyConnectDevices();
		} catch {
			// Keep last known device list on transient API errors.
		} finally {
			loadingSpotify = false;
		}
	}

	async function transferSpotify(dev: SpotifyConnectDevice) {
		if (transferringId) return;
		transferringId = dev.id;
		try {
			await api.spotifyTransferPlayback(dev.id, true);
			spotifyDevices = spotifyDevices.map((d) => ({ ...d, isActive: d.id === dev.id }));
			toast.success(`Switched Spotify Connect to ${isThisPc(dev.name) ? 'This PC' : dev.name}`);
			await fetchSpotifyDevices();
		} catch (e) {
			toast.error(`Failed to switch device: ${e}`);
		} finally {
			transferringId = null;
		}
	}

	async function fetchAudioDevices() {
		try {
			audioInfo = await api.getAudioDevices();
		} catch (e) {
			console.error('Failed to get audio devices', e);
		} finally {
			loadingAudio = false;
		}
	}

	async function selectDevice(name: string) {
		if (audioInfo) {
			audioInfo = { ...audioInfo, current: name };
		}
		try {
			await api.setAudioDevice(name);
			await fetchAudioDevices();
		} catch (e) {
			console.error('Failed to set audio device', e);
		}
	}

	onMount(() => {
		fetchStatus();
		fetchAudioDevices();
		api.spotifyHybridGetConfig()
			.then((cfg) => {
				if (cfg?.deviceName?.trim()) localDeviceName = cfg.deviceName.trim();
			})
			.catch(() => {});
		fetchSpotifyDevices(true);

		pollTimer = setInterval(() => {
			fetchStatus();
			if (ui.musicSource === 'spotify' || spotifyLoggedIn) {
				fetchSpotifyDevices();
			}
		}, 3500);
	});

	onDestroy(() => {
		if (pollTimer) clearInterval(pollTimer);
	});
</script>

<aside
	style={prefs.floatingSidebarRight ? 'width: calc(100% - 1rem); height: calc(100% - 1rem);' : 'width: 100%; height: 100%;'}
	class="info-sidebar relative flex max-w-[90vw] shrink-0 flex-col transition-[border-radius,margin] duration-200 {prefs.floatingSidebarRight
		? 'app-floating-panel m-2 rounded-2xl border border-border/70 bg-card/90 shadow-2xl backdrop-blur-xl'
		: 'w-full border-l border-border/70 bg-background/80 dark:bg-background/75 backdrop-blur-2xl shadow-2xl rounded-none m-0'}"
>
	<!-- Header -->
	<div class="flex items-center justify-between border-b border-border/60 bg-background/35 dark:bg-background/20 backdrop-blur-md px-4 py-3.5">
		<div class="flex items-center gap-2">
			<HugeiconsIcon icon={VolumeHighIcon} class="h-5 w-5 text-primary" />
			<h2 class="text-sm font-semibold">Playback & Devices</h2>
		</div>
		<Button variant="ghost" size="icon-sm" onclick={onClose} aria-label="Close" class="cursor-pointer hover:bg-foreground/10">
			<HugeiconsIcon icon={Cancel01Icon} class="h-4 w-4" />
		</Button>
	</div>

	<!-- Scrollable content -->
	<div class="flex-1 space-y-6 overflow-y-auto p-4">
		<!-- TOP SECTION: Spotify Connect Devices -->
		{#if ui.musicSource === 'spotify' || spotifyLoggedIn}
			<div class="space-y-3">
				<div class="flex items-center justify-between gap-2">
					<div class="flex items-center gap-1.5">
						<span class="text-xs font-semibold uppercase tracking-wider text-[#1DB954]">
							Spotify Connect
						</span>
						<span class="rounded-full border border-amber-500/40 bg-amber-500/15 px-1.5 py-0.5 text-[9px] font-semibold uppercase tracking-wide text-amber-300">
							Experimental
						</span>
					</div>
					<div class="flex items-center gap-1">
						{#if spotifyLoggedIn}
							<Button
								variant="ghost"
								size="sm"
								disabled={syncingRemote}
								onclick={syncRemotePlayback}
								title="Re-fetch audio currently playing on another Spotify Connect device"
								class="h-6 px-2 text-[10px] font-medium text-muted-foreground hover:text-foreground cursor-pointer"
							>
								{syncingRemote ? 'Syncing…' : 'Sync Playing'}
							</Button>
						{/if}
						<Button
							variant="ghost"
							size="icon-sm"
							onclick={() => fetchSpotifyDevices(true)}
							aria-label="Refresh Spotify Connect devices"
							class="h-6 w-6 cursor-pointer hover:bg-foreground/10"
						>
							<HugeiconsIcon
								icon={RefreshIcon}
								class="h-3.5 w-3.5 text-muted-foreground {loadingSpotify ? 'animate-spin' : ''}"
							/>
						</Button>
					</div>
				</div>

				{#if !spotifyLoggedIn}
					<div class="rounded-xl border border-dashed border-border/60 bg-muted/20 p-3.5 text-center">
						<div class="text-xs font-medium text-foreground">Not signed in to Spotify</div>
						<div class="mt-0.5 text-[10px] text-muted-foreground">
							Sign in under Settings → Spotify to see Connect devices
						</div>
					</div>
				{:else if loadingSpotify && spotifyDevices.length === 0}
					<div class="space-y-2">
						{#each { length: 2 } as _, i (i)}
							<div class="h-12 animate-pulse rounded-xl bg-muted/40"></div>
						{/each}
					</div>
				{:else if spotifyDevices.length > 0}
					<div class="space-y-1.5">
						{#each spotifyDevices as dev (dev.id)}
							<button
								type="button"
								disabled={transferringId === dev.id}
								onclick={() => transferSpotify(dev)}
								class="w-full flex items-center justify-between rounded-xl border p-3 text-left transition-all cursor-pointer disabled:opacity-60 {dev.isActive
									? 'border-[#1DB954]/50 bg-[#1DB954]/10 shadow-xs ring-1 ring-[#1DB954]/20'
									: 'border-border/60 bg-card/60 dark:bg-card/40 hover:bg-card/90 hover:border-border'}"
							>
								<div class="flex items-center gap-3 min-w-0 pr-2">
									<div class="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg {dev.isActive ? 'bg-[#1DB954] text-black' : 'bg-muted/80 text-foreground'}">
										{#if dev.deviceType.toLowerCase().includes('phone')}
											<HugeiconsIcon icon={SmartPhone01Icon} class="h-4.5 w-4.5" />
										{:else}
											<SpeakerIcon class="h-4.5 w-4.5" />
										{/if}
									</div>
									<div class="min-w-0 flex-1">
										<div class="text-xs font-semibold text-foreground truncate">
											{isThisPc(dev.name) ? 'This PC' : dev.name}
										</div>
										<div class="text-[10px] text-muted-foreground truncate">
											{isThisPc(dev.name) ? `${dev.name} • ` : ''}{dev.deviceType}{dev.volumePercent != null ? ` • ${dev.volumePercent}%` : ''}
										</div>
									</div>
								</div>
								{#if dev.isActive}
									<span class="inline-flex items-center gap-1 rounded-full bg-[#1DB954]/20 px-2 py-0.5 text-[10px] font-semibold text-[#1DB954] shrink-0">
										<HugeiconsIcon icon={CheckmarkCircle02Icon} class="h-3 w-3" />
										Active
									</span>
								{:else}
									<span class="text-[10px] font-medium text-muted-foreground shrink-0">
										{transferringId === dev.id ? 'Switching…' : 'Transfer'}
									</span>
								{/if}
							</button>
						{/each}
					</div>
				{:else}
					<div class="rounded-xl border border-dashed border-border/60 bg-muted/20 p-3.5 text-center">
						<div class="text-xs font-medium text-foreground">No active Spotify Connect devices</div>
						<div class="mt-0.5 text-[10px] text-muted-foreground">
							Start Nocturne's Spotify engine or open Spotify on another device
						</div>
					</div>
				{/if}
			</div>
		{/if}

		<!-- Play Anywhere (Linked Devices) — YouTube Music Mode -->
		{#if ui.musicSource !== 'spotify'}
		<div class="space-y-3.5">
				<div class="flex items-center justify-between">
					<span class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
						Where Audio Plays
					</span>
					<Button
						variant="ghost"
						size="icon-sm"
						onclick={fetchStatus}
						aria-label="Refresh status"
						class="h-6 w-6 cursor-pointer hover:bg-foreground/10"
					>
						<HugeiconsIcon icon={RefreshIcon} class="h-3.5 w-3.5 text-muted-foreground" />
					</Button>
				</div>

				<!-- Output Device Picker List -->
				<div class="space-y-1.5">
					<!-- This PC Device Option -->
					<button
						type="button"
						onclick={() => api.linkContinueHere()}
						class="w-full flex items-center justify-between rounded-xl border p-3 text-left transition-all cursor-pointer {!link.remote
							? 'border-primary/50 bg-primary/10 dark:bg-primary/15 shadow-xs ring-1 ring-primary/20'
							: 'border-border/60 bg-card/60 dark:bg-card/40 hover:bg-card/90 hover:border-border'}"
					>
						<div class="flex items-center gap-3 min-w-0 pr-2">
							<div class="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg {!link.remote ? 'bg-primary text-primary-foreground' : 'bg-muted/80 text-foreground'}">
								<SpeakerIcon class="h-4.5 w-4.5" />
							</div>
							<div class="min-w-0 flex-1">
								<div class="text-xs font-semibold text-foreground truncate">
									{link.selfName || 'This PC'}
								</div>
								<div class="text-[10px] text-muted-foreground truncate">
									Local playback engine & speakers
								</div>
							</div>
						</div>
						{#if !link.remote}
							<span class="inline-flex items-center gap-1 rounded-full bg-primary/20 px-2 py-0.5 text-[10px] font-semibold text-primary shrink-0">
								<HugeiconsIcon icon={CheckmarkCircle02Icon} class="h-3 w-3" />
								Active
							</span>
						{/if}
					</button>

					<!-- Linked Devices -->
					{#if link.devices.length > 0}
						{#each link.devices as dev (dev.id)}
							<button
								type="button"
								disabled={!dev.online && !dev.playing}
								onclick={() => (dev.playing ? api.linkContinueHere() : api.linkPlayOn(dev.id))}
								class="w-full flex items-center justify-between rounded-xl border p-3 text-left transition-all cursor-pointer disabled:opacity-50 {dev.playing
									? 'border-primary/50 bg-primary/10 dark:bg-primary/15 shadow-xs ring-1 ring-primary/20'
									: 'border-border/60 bg-card/60 dark:bg-card/40 hover:bg-card/90 hover:border-border'}"
							>
								<div class="flex items-center gap-3 min-w-0 pr-2">
									<div class="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg {dev.playing ? 'bg-primary text-primary-foreground' : 'bg-muted/80 text-foreground'}">
										<HugeiconsIcon icon={SmartPhone01Icon} class="h-4.5 w-4.5" />
									</div>
									<div class="min-w-0 flex-1">
										<div class="text-xs font-semibold text-foreground truncate">
											{dev.name}
										</div>
										<div class="text-[10px] text-muted-foreground truncate">
											{dev.playing ? 'Playing • Tap to continue on PC' : dev.online ? 'Play Anywhere • Online' : 'Offline'}
										</div>
									</div>
								</div>
								{#if dev.playing}
									<span class="inline-flex items-center gap-1 rounded-full bg-primary/20 px-2 py-0.5 text-[10px] font-semibold text-primary shrink-0">
										<HugeiconsIcon icon={CheckmarkCircle02Icon} class="h-3 w-3" />
										Active
									</span>
								{:else if dev.online}
									<span class="text-[10px] font-medium text-muted-foreground shrink-0">
										Play here
									</span>
								{/if}
							</button>
						{/each}
					{:else}
						<div class="rounded-xl border border-dashed border-border/60 bg-muted/20 p-3.5 text-center">
							<div class="mx-auto mb-1.5 flex h-7 w-7 items-center justify-center rounded-full bg-muted text-muted-foreground">
								<HugeiconsIcon icon={SmartPhone01Icon} class="h-3.5 w-3.5" />
							</div>
							<div class="text-xs font-medium text-foreground">No linked devices yet</div>
							<div class="mt-0.5 text-[10px] text-muted-foreground">
								Open Nocturne on your phone to connect over Wi-Fi
							</div>
						</div>
					{/if}
				</div>
			</div>
		{/if}

			<!-- Audio Output Devices Section -->
			<div>
				<div class="mb-2.5 flex items-center justify-between">
					<span class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
						Audio Output Devices
					</span>
					<Button
						variant="ghost"
						size="icon-sm"
						onclick={fetchAudioDevices}
						aria-label="Refresh audio devices"
						class="h-6 w-6 cursor-pointer hover:bg-foreground/10"
					>
						<HugeiconsIcon icon={RefreshIcon} class="h-3.5 w-3.5 text-muted-foreground" />
					</Button>
				</div>

				{#if loadingAudio}
					<div class="space-y-2">
						{#each { length: 3 } as _, i (i)}
							<div class="h-12 animate-pulse rounded-xl bg-muted/40"></div>
						{/each}
					</div>
				{:else if audioInfo && audioInfo.devices.length > 5}
					<div class="space-y-1.5">
						<select
							aria-label="Local audio output device"
							value={audioInfo.current || 'auto'}
							onchange={(e) => selectDevice(e.currentTarget.value)}
							class="w-full cursor-pointer rounded-xl border border-border/60 bg-card/80 px-3 py-2.5 text-xs font-medium text-foreground outline-none transition-colors hover:border-border focus:border-primary/60 focus:ring-1 focus:ring-primary/30"
						>
							{#each audioInfo.devices as device (device.name)}
								<option value={device.name} class="bg-popover text-popover-foreground">
									{device.description || (device.name === 'auto' ? 'System Default' : device.name)}
								</option>
							{/each}
						</select>
						<div class="px-1 text-[10px] text-muted-foreground">
							{audioInfo.devices.length} output devices available
						</div>
					</div>
				{:else if audioInfo && audioInfo.devices.length > 0}
					<div class="space-y-1.5">
						{#each audioInfo.devices as device (device.name)}
							{@const isSelected = audioInfo.current === device.name || (audioInfo.current === '' && device.name === 'auto')}
							<button
								type="button"
								onclick={() => selectDevice(device.name)}
								class="w-full flex items-center justify-between rounded-xl border p-3 text-left transition-all cursor-pointer {isSelected
									? 'border-primary/50 bg-primary/10 dark:bg-primary/15 shadow-xs ring-1 ring-primary/20'
									: 'border-border/60 bg-card/60 dark:bg-card/40 hover:bg-card/90 hover:border-border'}"
							>
								<div class="flex items-center gap-3 min-w-0 pr-2">
									<div class="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg {isSelected ? 'bg-primary text-primary-foreground' : 'bg-muted/80 text-foreground'}">
										<HugeiconsIcon icon={VolumeHighIcon} class="h-4 w-4" />
									</div>
									<div class="min-w-0 flex-1">
										<div class="text-xs font-medium text-foreground truncate" title={device.description}>
											{device.description || device.name}
										</div>
										<div class="text-[10px] text-muted-foreground truncate" title={device.name}>
											{device.name === 'auto' ? 'System Default' : device.name}
										</div>
									</div>
								</div>
								{#if isSelected}
									<span class="inline-flex items-center gap-1 rounded-full bg-primary/20 px-2 py-0.5 text-[10px] font-semibold text-primary shrink-0">
										<HugeiconsIcon icon={CheckmarkCircle02Icon} class="h-3 w-3" />
										Active
									</span>
								{/if}
							</button>
						{/each}
					</div>
				{:else}
					<div class="rounded-xl border border-dashed border-border/60 bg-muted/20 p-3 text-center text-xs text-muted-foreground">
						No audio output devices detected
					</div>
				{/if}
			</div>
	</div>
</aside>
