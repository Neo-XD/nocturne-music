<script lang="ts">
	import { beforeNavigate } from '$app/navigation';
	import { HugeiconsIcon } from '@hugeicons/svelte';
	import { Maximize01Icon, Minimize01Icon, Cancel01Icon } from '@hugeicons/core-free-icons';
	import { Button } from '$lib/components/ui/button';
	import LyricsView from './LyricsView.svelte';
	import { prefs } from '$lib/player.svelte';

	let {
		onClose,
		onWidthChange,
		onResizingChange,
		onExpandedChange
	}: {
		onClose: () => void;
		queueOpen?: boolean;
		onWidthChange?: (width: number) => void;
		onResizingChange?: (resizing: boolean) => void;
		onExpandedChange?: (expanded: boolean) => void;
	} = $props();

	let expanded = $state(false);
	let sidebarWidth = $state(
		typeof localStorage !== 'undefined'
			? Math.min(650, Math.max(280, parseInt(localStorage.getItem('lyricsSidebarWidth') || '320', 10) || 320))
			: 320
	);

	function startResize(e: MouseEvent) {
		e.preventDefault();
		const startX = e.clientX;
		const startWidth = sidebarWidth;
		onResizingChange?.(true);

		function onMouseMove(ev: MouseEvent) {
			const delta = startX - ev.clientX;
			const newWidth = Math.min(650, Math.max(280, Math.round(startWidth + delta)));
			sidebarWidth = newWidth;
			onWidthChange?.(newWidth);
			try {
				localStorage.setItem('lyricsSidebarWidth', newWidth.toString());
			} catch {}
		}

		function onMouseUp() {
			onResizingChange?.(false);
			window.removeEventListener('mousemove', onMouseMove);
			window.removeEventListener('mouseup', onMouseUp);
		}

		window.addEventListener('mousemove', onMouseMove);
		window.addEventListener('mouseup', onMouseUp);
	}

	$effect(() => {
		onWidthChange?.(sidebarWidth);
	});

	$effect(() => {
		onExpandedChange?.(expanded);
		return () => onExpandedChange?.(false);
	});

	// Expanded, the panel covers the page — so navigating anywhere means the user wants to see that
	// page, not the lyrics. The docked panel sits beside the content, so it stays put.
	beforeNavigate(() => {
		if (expanded) onClose();
	});
</script>

<aside
	style={!expanded ? (prefs.floatingSidebarRight ? 'width: calc(100% - 1rem); height: calc(100% - 1rem);' : 'width: 100%; height: 100%;') : ''}
	class={expanded
		? 'absolute inset-0 z-50 flex h-full w-full flex-col bg-card/95 dark:bg-card/90 backdrop-blur-2xl shadow-2xl'
		: `relative z-10 flex max-w-[85vw] shrink-0 flex-col transition-[border-radius,margin] duration-200 ${prefs.floatingSidebarRight
			? 'app-floating-panel m-2 rounded-2xl border border-border/70 bg-card/90 shadow-2xl backdrop-blur-xl'
			: 'w-full border-l border-border/70 bg-card/85 dark:bg-card/80 backdrop-blur-2xl shadow-2xl rounded-none m-0'}`}
>
	{#if !expanded}
		<!-- Draggable left edge resize handle -->
		<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
		<!-- svelte-ignore a11y_no_static_element_interactions -->
		<div
			class="absolute left-0 top-0 bottom-0 w-1.5 hover:w-2 hover:bg-primary/50 cursor-col-resize z-30 transition-all select-none"
			onmousedown={startResize}
			role="separator"
			aria-orientation="vertical"
			tabindex="-1"
			title="Drag to resize lyrics sidebar"
		></div>
	{/if}
	<div class="flex items-center justify-between border-b px-4 py-3">
		<h2 class="font-heading text-sm font-semibold">Lyrics</h2>
		<div class="flex items-center gap-1">
			<Button
				variant="ghost"
				size="icon-sm"
				onclick={() => (expanded = !expanded)}
				aria-label={expanded ? 'Shrink lyrics' : 'Expand lyrics'}
				class="hover:text-foreground"
			>
				<HugeiconsIcon
					icon={Maximize01Icon}
					altIcon={Minimize01Icon}
					showAlt={expanded}
					class="h-4 w-4"
				/>
			</Button>
			<Button
				variant="ghost"
				size="icon-sm"
				onclick={onClose}
				aria-label="Close lyrics"
				class="hover:text-foreground"
			>
				<HugeiconsIcon icon={Cancel01Icon} class="h-4 w-4" />
			</Button>
		</div>
	</div>
	<LyricsView {expanded} />
</aside>
