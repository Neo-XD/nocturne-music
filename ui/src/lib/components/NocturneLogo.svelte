<script lang="ts">
	import classicIcon from '$lib/assets/icon.png';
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
	<img src={classicIcon} alt="" class="{className} object-contain" />
{/if}
