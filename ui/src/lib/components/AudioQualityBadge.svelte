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

	const colorClasses = $derived(
		isAtmos
			? 'bg-sky-500/15 text-sky-400 border-sky-500/35'
			: isHires
				? 'bg-amber-500/15 text-amber-400 border-amber-500/30'
				: isLossless
					? 'bg-emerald-500/15 text-emerald-400 border-emerald-500/30'
					: isOpus
						? 'bg-purple-500/15 text-purple-400 border-purple-500/30'
						: isAac
							? 'bg-blue-500/15 text-blue-400 border-blue-500/30'
							: isOgg
								? 'bg-teal-500/15 text-teal-400 border-teal-500/30'
								: 'bg-muted/60 text-muted-foreground border-border/40'
	);
</script>

{#if (prefs.showAudioQuality || isAtmos) && raw}
	{#if size === 'xs'}
		<span
			class="inline-flex items-center px-1 py-0.2 rounded text-[7.5px] font-black tracking-wider uppercase border select-none shrink-0 leading-none {colorClasses} {className}"
			title="Audio Quality: {badgeLabel}"
		>
			{badgeLabel}
		</span>
	{:else}
		<div class="inline-flex items-center gap-1 select-none shrink-0 {className}" in:fade={{ duration: 150 }}>
			<span
				class="inline-flex items-center gap-1 px-1.5 py-0.5 rounded border leading-none uppercase font-extrabold tracking-wider {size === 'md'
					? 'text-[10.5px]'
					: 'text-[9px]'} {colorClasses}"
				title="Audio Quality: {badgeLabel}"
			>
				{#if isAtmos}
					<span class="inline-flex items-center gap-0.5">
						<span class="size-1 rounded-full bg-sky-400 animate-pulse"></span>
						<span class="size-1 rounded-full bg-sky-300"></span>
					</span>
				{/if}
				{badgeLabel}
			</span>
		</div>
	{/if}
{/if}
