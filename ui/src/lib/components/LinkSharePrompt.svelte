<script lang="ts">
	import { fly } from 'svelte/transition';
	import { cubicOut } from 'svelte/easing';
	import { Button } from '$lib/components/ui/button';
	import { link } from '$lib/link.svelte';
	import * as api from '$lib/api';

	let busy = $state(false);

	async function answer(on: boolean) {
		const p = link.prompt;
		if (!p || busy) return;
		busy = true;
		try {
			await api.linkSetSharing(p.id, on);
		} finally {
			busy = false;
		}
	}
</script>

{#if link.prompt}
	<div
		transition:fly={{ y: 16, duration: 220, easing: cubicOut }}
		class="fixed bottom-24 left-1/2 z-[100] flex -translate-x-1/2 items-center gap-3 rounded-xl border border-border/80 bg-card/95 px-4 py-2.5 text-sm shadow-xl backdrop-blur-xl"
	>
		<span class="text-foreground">
			Share listening history and recent searches with <strong>{link.prompt.name}</strong>?
		</span>
		<div class="flex items-center gap-1.5 shrink-0">
			<Button size="sm" variant="default" onclick={() => answer(true)} disabled={busy}>
				Share
			</Button>
			<Button size="sm" variant="ghost" onclick={() => answer(false)} disabled={busy}>
				Not now
			</Button>
		</div>
	</div>
{/if}
