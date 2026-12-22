<script lang="ts">
	import type { AiVerdict } from '$lib/aifilter.svelte';

	let { verdict, class: className = '' }: { verdict: AiVerdict; class?: string } = $props();

	const title = $derived(
		verdict === 'hide'
			? 'AI-generated artist (community list / marked AI)'
			: 'Suspected AI-generated artist (community list)'
	);
</script>

{#if verdict !== 'clean'}
	<span
		class="shrink-0 rounded px-1 py-px text-[9px] font-bold uppercase tracking-wider border {verdict ===
		'hide'
			? 'border-amber-500/45 bg-amber-500/15 text-amber-400'
			: 'border-amber-500/30 bg-amber-500/10 text-amber-300/90'} {className}"
		{title}
	>
		{verdict === 'hide' ? 'AI' : 'AI?'}
	</span>
{/if}
