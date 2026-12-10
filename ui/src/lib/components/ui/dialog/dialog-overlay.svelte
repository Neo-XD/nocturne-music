<script lang="ts">
	import { Dialog as DialogPrimitive } from "bits-ui";
	import { cn } from "$lib/utils.js";

	let {
		ref = $bindable(null),
		class: className,
		stacked = false,
		...restProps
	}: DialogPrimitive.OverlayProps & { stacked?: boolean } = $props();
</script>

<DialogPrimitive.Overlay
	bind:ref
	data-slot="dialog-overlay"
	class={cn(
		"data-open:animate-in data-closed:animate-out data-closed:fade-out-0 data-open:fade-in-0 duration-100 fixed inset-0 isolate z-50",
		stacked ? "bg-black/55" : "bg-black/20 dark:bg-black/30 supports-backdrop-filter:backdrop-blur-xs",
		className
	)}
	{...restProps}
/>
