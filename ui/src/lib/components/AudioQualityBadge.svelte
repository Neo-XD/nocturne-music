<script lang="ts">
	import { fade } from 'svelte/transition';
	import * as Popover from '$lib/components/ui/popover';
	import * as api from '$lib/api';
	import { prefs, openUpgradeQuality } from '$lib/player.svelte';

	let {
		quality = null,
		size = 'sm',
		interactive = true,
		class: className = ''
	}: {
		quality?: string | null;
		size?: 'xs' | 'sm' | 'md';
		showDetails?: boolean;
		interactive?: boolean;
		class?: string;
	} = $props();

	let open = $state(false);
	let details = $state<api.AudioStreamDetails | null>(null);
	let loadingDetails = $state(false);

	$effect(() => {
		if (!open) return;
		loadingDetails = true;
		void api
			.getAudioStreamInfo()
			.then((d) => {
				details = d;
			})
			.catch(() => {})
			.finally(() => {
				loadingDetails = false;
			});
	});

	const sampleRateLabel = $derived(
		details?.sampleRate ? `${(details.sampleRate / 1000).toFixed(details.sampleRate % 1000 === 0 ? 0 : 1)} kHz` : '—'
	);
	const bitDepthLabel = $derived(details?.bitDepth ? `${details.bitDepth}-bit` : '—');
	const bitrateLabel = $derived(
		details?.bitrateKbps ? `${details.bitrateKbps.toLocaleString()} kbps` : '—'
	);
	const channelsLabel = $derived.by(() => {
		const ch = details?.channels;
		if (!ch) return '—';
		if (ch === 1) return 'Mono (1ch)';
		if (ch === 2) return 'Stereo (2ch)';
		if (ch === 6) return '5.1 Surround (6ch)';
		if (ch === 8) return '7.1 Surround (8ch)';
		return `${ch}ch`;
	});

	const raw = $derived((quality ?? '').trim());
	const rawUpper = $derived(raw.toUpperCase());

	const isAtmos = $derived(
		rawUpper.includes('ATMOS') ||
		rawUpper.includes('DOLBY') ||
		rawUpper.includes('EAC3') ||
		rawUpper.includes('E-AC-3') ||
		rawUpper.includes('EC3') ||
		rawUpper.includes('EC-3') ||
		rawUpper.includes('DD+') ||
		rawUpper.includes('DDP') ||
		rawUpper.includes('JOC') ||
		rawUpper.includes('SPATIAL')
	);
	const isDolbyDigitalPlus = $derived(
		isAtmos &&
		(rawUpper.includes('PLUS') || rawUpper.includes('DD+') || rawUpper.includes('DDP') || rawUpper.includes('EAC3')) &&
		!rawUpper.includes('ATMOS')
	);
	const isHires = $derived(
		!isAtmos && (rawUpper.includes('HI-RES') || rawUpper.includes('HI_RES') || rawUpper.includes('HIRES'))
	);
	const isLossless = $derived(
		!isAtmos && !isHires && (rawUpper.includes('LOSSLESS') || rawUpper.includes('FLAC') || rawUpper.includes('ALAC') || rawUpper.includes('WAV'))
	);
	const isOpus = $derived(!isAtmos && !isHires && !isLossless && rawUpper.includes('OPUS'));
	const isAac = $derived(!isAtmos && !isHires && !isLossless && (rawUpper.includes('AAC') || rawUpper.includes('M4A')));
	const isOgg = $derived(!isAtmos && !isHires && !isLossless && (rawUpper.includes('OGG') || rawUpper.includes('VORBIS')));
	const isMp3 = $derived(!isAtmos && !isHires && !isLossless && rawUpper.includes('MP3'));

	const kbps = $derived.by(() => {
		const m = rawUpper.match(/(\d+)\s*KBPS/);
		return m ? Number(m[1]) : null;
	});

	// Always normalize to a single uniform tier badge (no mixed bitrates or sample rates).
	const badgeLabel = $derived.by(() => {
		if (isDolbyDigitalPlus) return 'DD+';
		if (isAtmos) return 'ATMOS';
		if (isHires) return 'HIRES';
		if (isLossless) return 'LOSSLESS';
		if (isOpus) {
			if (rawUpper.includes('HIGH') || (kbps !== null && kbps >= 128)) return 'OPUS HIGH';
			if (rawUpper.includes('MED') || (kbps !== null && kbps >= 64)) return 'OPUS MED';
			if (rawUpper.includes('LOW') || (kbps !== null && kbps > 0)) return 'OPUS LOW';
			return 'OPUS HIGH';
		}
		if (isAac) {
			if (rawUpper.includes('HIGH') || (kbps !== null && kbps >= 192)) return 'AAC HIGH';
			if (rawUpper.includes('MED') || (kbps !== null && kbps >= 96)) return 'AAC MED';
			if (rawUpper.includes('LOW') || (kbps !== null && kbps > 0)) return 'AAC LOW';
			return 'AAC MED';
		}
		if (isOgg) {
			if (rawUpper.includes('HIGH') || (kbps !== null && kbps >= 256)) return 'OGG HIGH';
			if (rawUpper.includes('MED') || (kbps !== null && kbps >= 128)) return 'OGG MED';
			if (rawUpper.includes('LOW') || (kbps !== null && kbps > 0)) return 'OGG LOW';
			return 'OGG HIGH';
		}
		if (isMp3) {
			if (rawUpper.includes('HIGH') || (kbps !== null && kbps >= 256)) return 'MP3 HIGH';
			if (rawUpper.includes('MED') || (kbps !== null && kbps >= 128)) return 'MP3 MED';
			if (rawUpper.includes('LOW') || (kbps !== null && kbps > 0)) return 'MP3 LOW';
			return 'MP3 HIGH';
		}
		return rawUpper || 'AUDIO';
	});

	const badgeClasses = 'bg-foreground/[0.08] text-foreground/80 border-foreground/15';
	const iconSize = $derived(size === 'xs' ? 'h-2.5 w-auto' : size === 'md' ? 'h-3.5 w-auto' : 'h-3 w-auto');
</script>

{#snippet losslessLogo(sz?: string)}
	<!-- Apple Music triple-wave Lossless mark -->
	<svg
		viewBox="0 0 36 22"
		fill="none"
		aria-hidden="true"
		shape-rendering="geometricPrecision"
		class="{sz ?? iconSize} shrink-0"
	>
		<path
			d="M2.5 15.5C4.2 8 6.8 3.5 9.5 3.5C13.2 3.5 15.2 18.5 19.2 18.5C21.8 18.5 23.6 14 25.2 9.5"
			stroke="currentColor"
			stroke-width="1.35"
			stroke-linecap="round"
		/>
		<path
			d="M7.5 15.5C9.2 8 11.8 3.5 14.5 3.5C18.2 3.5 20.2 18.5 24.2 18.5C26.8 18.5 28.6 14 30.2 9.5"
			stroke="currentColor"
			stroke-width="1.35"
			stroke-linecap="round"
		/>
		<path
			d="M12.5 15.5C14.2 8 16.8 3.5 19.5 3.5C23.2 3.5 25.2 18.5 29.2 18.5C31.4 18.5 32.8 14.8 34 10.5"
			stroke="currentColor"
			stroke-width="1.35"
			stroke-linecap="round"
		/>
	</svg>
{/snippet}

{#snippet dolbyLogo(sz?: string)}
	<!-- Solid Dolby Double-D mark -->
	<svg
		viewBox="0 0 24 16"
		fill="currentColor"
		aria-hidden="true"
		shape-rendering="geometricPrecision"
		class="{sz ?? iconSize} shrink-0"
	>
		<path d="M1 1h2.5a7 7 0 0 1 0 14H1V1z" />
		<path d="M23 1h-2.5a7 7 0 0 0 0 14H23V1z" />
	</svg>
{/snippet}

{#snippet badgePill()}
	<span
		class="inline-flex items-center rounded border leading-none uppercase font-bold tracking-wider select-none shrink-0 {size === 'xs'
			? 'gap-1 px-1.5 py-0.5 text-[7.5px]'
			: size === 'md'
				? 'gap-1.5 px-1.5 py-0.5 text-[10.5px]'
				: 'gap-1.5 px-1.5 py-0.5 text-[9px]'} {badgeClasses}"
		title="Audio Quality: {badgeLabel} (click for stream details)"
	>
		{#if isAtmos}
			{@render dolbyLogo()}
		{:else if isHires || isLossless}
			{@render losslessLogo()}
		{/if}
		<span>{badgeLabel}</span>
	</span>
{/snippet}

{#if (prefs.showAudioQuality || isAtmos) && raw}
	{#if interactive}
		<Popover.Root bind:open>
			<Popover.Trigger
				type="button"
				onclick={(e) => e.stopPropagation()}
				class="inline-flex shrink-0 cursor-pointer items-center transition-opacity hover:opacity-100 focus-visible:outline-none {className}"
			>
				{@render badgePill()}
			</Popover.Trigger>
			<Popover.Content
				side="top"
				align="center"
				sideOffset={10}
				class="z-[70] w-72 gap-0 overflow-hidden rounded-2xl border border-border/70 bg-popover/95 p-0 shadow-2xl backdrop-blur-2xl"
			>
				<div class="flex items-center justify-between gap-2 border-b border-border/60 px-3.5 py-2.5">
					<div class="flex items-center gap-2 min-w-0">
						{#if isAtmos}
							{@render dolbyLogo('h-3.5 w-auto text-foreground')}
						{:else if isHires || isLossless}
							{@render losslessLogo('h-4 w-auto text-foreground')}
						{/if}
						<span class="truncate text-xs font-bold tracking-wide uppercase text-foreground">
							{badgeLabel}
						</span>
					</div>
					{#if details?.bitPerfect}
						<span class="rounded-full border border-emerald-500/30 bg-emerald-500/15 px-2 py-0.5 text-[10px] font-semibold text-emerald-400">
							Bit-Perfect
						</span>
					{/if}
				</div>

				<div class="grid grid-cols-2 gap-x-3 gap-y-2.5 px-3.5 py-3 text-xs">
					<div>
						<p class="text-[10px] uppercase tracking-wider text-muted-foreground">Codec</p>
						<p class="font-semibold uppercase text-foreground">{details?.codec ?? (loadingDetails ? '…' : '—')}</p>
					</div>
					<div>
						<p class="text-[10px] uppercase tracking-wider text-muted-foreground">Bitrate</p>
						<p class="font-semibold tabular-nums text-foreground">{loadingDetails && !details ? '…' : bitrateLabel}</p>
					</div>
					<div>
						<p class="text-[10px] uppercase tracking-wider text-muted-foreground">Sample rate</p>
						<p class="font-semibold tabular-nums text-foreground">{loadingDetails && !details ? '…' : sampleRateLabel}</p>
					</div>
					<div>
						<p class="text-[10px] uppercase tracking-wider text-muted-foreground">Bit depth</p>
						<p class="font-semibold tabular-nums text-foreground">{loadingDetails && !details ? '…' : bitDepthLabel}</p>
					</div>
					<div>
						<p class="text-[10px] uppercase tracking-wider text-muted-foreground">Channels</p>
						<p class="font-semibold text-foreground">{loadingDetails && !details ? '…' : channelsLabel}</p>
					</div>
					<div>
						<p class="text-[10px] uppercase tracking-wider text-muted-foreground">Source</p>
						<p class="truncate font-semibold text-foreground" title={details?.source ?? ''}>
							{details?.source ?? (loadingDetails ? '…' : '—')}
						</p>
					</div>
				</div>

				<div class="border-t border-border/60 p-1.5">
					<button
						type="button"
						onclick={() => {
							open = false;
							openUpgradeQuality();
						}}
						class="flex w-full cursor-pointer items-center justify-center rounded-lg px-2.5 py-1.5 text-xs font-medium text-muted-foreground transition-colors hover:bg-foreground/10 hover:text-foreground"
					>
						Switch stream quality
					</button>
				</div>
			</Popover.Content>
		</Popover.Root>
	{:else}
		<span class="inline-flex shrink-0 items-center {className}" in:fade={{ duration: 150 }}>
			{@render badgePill()}
		</span>
	{/if}
{/if}
