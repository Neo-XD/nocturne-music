<script lang="ts">
	// Mobile-style centered update popup modal with release notes & live download progress.
	import { HugeiconsIcon } from '@hugeicons/svelte';
	import {
		Download04Icon,
		LinkSquare02Icon,
		SparklesIcon,
		Alert02Icon
	} from '@hugeicons/core-free-icons';
	import * as Dialog from '$lib/components/ui/dialog';
	import { Button } from '$lib/components/ui/button';
	import { installUpdate, openDownloadPage, updateState } from '$lib/updater.svelte';
	import logo from '$lib/assets/icon.png';

	function fmtMb(bytes: number): string {
		if (!bytes || bytes <= 0) return '';
		return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
	}

	const notesLines = $derived.by(() => {
		const raw = updateState.available?.notes?.trim() ?? '';
		if (!raw) return [];
		return raw
			.split(/\r?\n/)
			.map((l) => l.trim())
			.filter(Boolean)
			.slice(0, 24);
	});
</script>

<Dialog.Root bind:open={updateState.dialogOpen}>
	<Dialog.Content class="overflow-hidden border-border/70 bg-card/95 p-0 backdrop-blur-2xl sm:max-w-md">
		{#if updateState.available}
			<!-- Header Banner -->
			<div class="relative overflow-hidden border-b border-border/50 bg-gradient-to-br from-primary/20 via-primary/8 to-transparent px-6 pt-6 pb-5">
				<div class="flex items-center gap-3.5">
					<img
						src={logo}
						alt="Nocturne Music"
						class="h-12 w-12 shrink-0 rounded-2xl object-cover shadow-lg ring-1 ring-white/15"
					/>
					<div class="min-w-0 flex-1">
						<div class="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-primary">
							<HugeiconsIcon icon={SparklesIcon} class="h-3.5 w-3.5" />
							<span>Update Available</span>
						</div>
						<Dialog.Title class="mt-0.5 font-heading text-xl font-bold tracking-tight text-foreground">
							Nocturne v{updateState.available.version}
						</Dialog.Title>
						{#if updateState.available.currentVersion}
							<p class="mt-0.5 text-xs text-muted-foreground">
								v{updateState.available.currentVersion} → v{updateState.available.version}
							</p>
						{/if}
					</div>
				</div>
			</div>

			<!-- Body: Release Notes + Progress / Error -->
			<div class="space-y-4 px-6 py-5">
				{#if notesLines.length > 0}
					<div class="space-y-1.5">
						<p class="text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
							What's new
						</p>
						<div class="max-h-48 space-y-1.5 overflow-y-auto rounded-xl border border-border/50 bg-muted/35 p-3.5 text-xs leading-relaxed text-foreground/85">
							{#each notesLines as line, idx (idx)}
								{#if line.startsWith('#')}
									<p class="pt-1 font-semibold text-foreground">{line.replace(/^#+\s*/, '')}</p>
								{:else if line.startsWith('- ') || line.startsWith('* ')}
									<p class="pl-2 text-muted-foreground">• {line.slice(2)}</p>
								{:else}
									<p class="text-muted-foreground">{line}</p>
								{/if}
							{/each}
						</div>
					</div>
				{:else}
					<p class="text-sm text-muted-foreground">
						A new version of Nocturne Music is ready to download and install.
					</p>
				{/if}

				{#if updateState.installing}
					<div class="space-y-2 rounded-xl border border-primary/25 bg-primary/8 p-3.5">
						<div class="flex items-center justify-between text-xs font-medium">
							<span class="text-foreground">
								{updateState.stage === 'installing'
									? 'Launching installer...'
									: 'Downloading update...'}
							</span>
							<span class="tabular-nums text-primary">
								{#if updateState.totalBytes > 0}
									{Math.round(updateState.progress)}% · {fmtMb(updateState.downloadedBytes)} / {fmtMb(updateState.totalBytes)}
								{:else if updateState.downloadedBytes > 0}
									{fmtMb(updateState.downloadedBytes)}
								{:else}
									Starting...
								{/if}
							</span>
						</div>
						<div class="h-2 w-full overflow-hidden rounded-full bg-muted">
							<div
								class="h-full rounded-full bg-primary transition-all duration-150 ease-out"
								style="width: {Math.max(4, Math.min(100, updateState.progress))}%"
							></div>
						</div>
					</div>
				{/if}

				{#if updateState.stage === 'error' && updateState.error}
					<div class="flex items-start gap-2.5 rounded-xl border border-destructive/30 bg-destructive/10 p-3 text-xs text-destructive">
						<HugeiconsIcon icon={Alert02Icon} class="mt-0.5 h-4 w-4 shrink-0" />
						<span class="min-w-0 flex-1">{updateState.error}</span>
					</div>
				{/if}
			</div>

			<!-- Footer Actions -->
			<div class="flex items-center justify-between gap-2 border-t border-border/50 bg-muted/20 px-6 py-4">
				<Button
					variant="ghost"
					size="sm"
					onclick={openDownloadPage}
					disabled={updateState.installing}
					class="gap-1.5 text-xs text-muted-foreground hover:text-foreground cursor-pointer"
				>
					<HugeiconsIcon icon={LinkSquare02Icon} class="h-3.5 w-3.5" />
					<span>Release page</span>
				</Button>
				<div class="flex items-center gap-2">
					<Button
						variant="outline"
						size="sm"
						onclick={() => (updateState.dialogOpen = false)}
						disabled={updateState.installing}
						class="cursor-pointer"
					>
						Later
					</Button>
					<Button
						size="sm"
						onclick={installUpdate}
						disabled={updateState.installing}
						class="gap-1.5 cursor-pointer"
					>
						<HugeiconsIcon icon={Download04Icon} class="h-4 w-4" />
						<span>
							{#if updateState.installing}
								Updating...
							{:else if updateState.canInstall}
								Download & Install
							{:else}
								Download
							{/if}
						</span>
					</Button>
				</div>
			</div>
		{/if}
	</Dialog.Content>
</Dialog.Root>
