<script lang="ts">
	import { appearance, type LogoStyle } from '$lib/theme.svelte';

	let {
		class: className = 'h-5 w-5',
		variant
	}: {
		class?: string;
		/** Override the global logoStyle preference (used for previews in Settings). */
		variant?: LogoStyle;
	} = $props();

	const mode = $derived(variant ?? appearance.logoStyle);
</script>

{#if mode === 'monochrome'}
	<svg
		viewBox="0 0 64 64"
		fill="none"
		aria-hidden="true"
		shape-rendering="geometricPrecision"
		class={className}
	>
		<path
			d="M30.5 14C20.4 16 14 25.1 15.6 35.4C17.2 45.7 26.7 52.8 37.1 51.2C43.2 50.2 48.2 46.5 51.1 41.4C47.7 42.9 43.9 43.5 39.9 42.9C30.4 41.4 23.9 32.6 25.3 23.1C25.9 19.4 27.8 16.2 30.5 14Z"
			stroke="currentColor"
			stroke-width="3.6"
			stroke-linecap="round"
			stroke-linejoin="round"
		/>
	</svg>
{:else}
	<svg
		viewBox="0 0 64 64"
		fill="none"
		aria-hidden="true"
		shape-rendering="geometricPrecision"
		class={className}
	>
		<rect
			x="2"
			y="2"
			width="60"
			height="60"
			rx="15"
			fill="#111113"
			stroke="rgba(255,255,255,0.14)"
			stroke-width="2"
		/>
		<path
			d="M30.5 15.5C21.3 17.3 15.5 25.6 17 35C18.5 44.4 27.1 50.8 36.5 49.3C42.1 48.4 46.6 45 49.2 40.4C46.1 41.8 42.6 42.3 39 41.7C30.4 40.4 24.5 32.4 25.8 23.8C26.4 20.4 28.1 17.5 30.5 15.5Z"
			stroke="#FFFFFF"
			stroke-width="3"
			stroke-linecap="round"
			stroke-linejoin="round"
		/>
	</svg>
{/if}
