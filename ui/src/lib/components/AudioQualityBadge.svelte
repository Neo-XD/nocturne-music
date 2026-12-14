<script lang="ts">
	import { fade } from 'svelte/transition';
	import { prefs } from '$lib/player.svelte';

	let {
		quality = null,
		size = 'sm',
		class: className = ''
	}: {
		quality?: string | null;
		size?: 'xs' | 'sm' | 'md';
		showDetails?: boolean;
		class?: string;
	} = $props();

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

{#snippet losslessLogo()}
	<!-- Apple Music triple-wave Lossless mark -->
	<svg
		viewBox="0 0 36 22"
		fill="none"
		aria-hidden="true"
		class="{iconSize} shrink-0"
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

{#snippet dolbyLogo()}
	<!-- Solid Dolby Double-D mark -->
	<svg
		viewBox="0 0 24 16"
		fill="currentColor"
		aria-hidden="true"
		class="{iconSize} shrink-0"
	>
		<path d="M1 1h2.5a7 7 0 0 1 0 14H1V1z" />
		<path d="M23 1h-2.5a7 7 0 0 0 0 14H23V1z" />
	</svg>
{/snippet}

{#if (prefs.showAudioQuality || isAtmos) && raw}
	{#if size === 'xs'}
		<span
			class="inline-flex items-center gap-1 px-1.5 py-0.5 rounded text-[7.5px] font-bold tracking-wider uppercase border select-none shrink-0 leading-none {badgeClasses} {className}"
			title="Audio Quality: {badgeLabel}"
		>
			{#if isAtmos}
				{@render dolbyLogo()}
			{:else if isHires || isLossless}
				{@render losslessLogo()}
			{/if}
			<span>{badgeLabel}</span>
		</span>
	{:else}
		<div class="inline-flex items-center gap-1 select-none shrink-0 {className}" in:fade={{ duration: 150 }}>
			<span
				class="inline-flex items-center gap-1.5 px-1.5 py-0.5 rounded border leading-none uppercase font-bold tracking-wider {size === 'md'
					? 'text-[10.5px]'
					: 'text-[9px]'} {badgeClasses}"
				title="Audio Quality: {badgeLabel}"
			>
				{#if isAtmos}
					{@render dolbyLogo()}
				{:else if isHires || isLossless}
					{@render losslessLogo()}
				{/if}
				<span>{badgeLabel}</span>
			</span>
		</div>
	{/if}
{/if}
