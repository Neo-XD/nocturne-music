<script lang="ts">
	import { tick, untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { HugeiconsIcon } from '@hugeicons/svelte';
	import {
		ArrowUp01Icon,
		Loading03Icon,
		PencilEdit02Icon,
		Search01Icon,
		Time02Icon
	} from '@hugeicons/core-free-icons';
	import * as Popover from '$lib/components/ui/popover';
	import LyricsSyncDock from './LyricsSyncDock.svelte';
	import * as api from '$lib/api';
	import { lyricsSync, toast } from '$lib/player.svelte';

	let {
		lyrics,
		videoId,
		title,
		artists,
		album,
		duration,
		open = $bindable(false)
	}: {
		lyrics: api.Lyrics | null;
		videoId: string;
		title: string;
		artists: string;
		album?: string;
		duration?: number;
		open?: boolean;
	} = $props();

	let searchOpen = $state(false);
	let titleQuery = $state('');
	let artistQuery = $state('');
	let titleInput = $state<HTMLInputElement | null>(null);
	let searching = $state(false);
	let applyingId = $state<string | null>(null);
	let candidates = $state<api.LyricCandidate[]>([]);
	let loadedFor = '';
	let searchGen = 0;

	const offsetMs = $derived(lyricsSync.currentOffsetMs);
	const formattedOffset = $derived(
		offsetMs === 0 ? '' : offsetMs > 0 ? `+${offsetMs}ms` : `${offsetMs}ms`
	);

	const attribution = $derived.by(() => {
		if (!lyrics) return 'Find lyrics';
		if (lyrics.authors?.length) {
			return `Synced by ${lyrics.authors.join(', ')} · ${lyrics.source}`;
		}
		if (lyrics.via) {
			return `Lyrics from ${lyrics.source} · via ${lyrics.via}`;
		}
		return lyrics.source.startsWith('Source:') ? lyrics.source : `Lyrics from ${lyrics.source}`;
	});

	let lastVideoId = '';
	$effect(() => {
		if (videoId === lastVideoId) return;
		lastVideoId = videoId;
		open = false;
		searchOpen = false;
		candidates = [];
		loadedFor = '';
	});

	$effect(() => {
		if (!open) return;
		untrack(() => {
			if (loadedFor !== videoId) {
				titleQuery = title;
				artistQuery = artists;
				if (!lyrics) searchOpen = true;
				void runSearch(title.trim(), artists.trim(), true);
			}
		});
	});

	async function toggleSearch() {
		searchOpen = !searchOpen;
		if (searchOpen) {
			if (!titleQuery && !artistQuery) {
				titleQuery = title;
				artistQuery = artists;
			}
			await tick();
			titleInput?.select();
		}
	}

	async function runSearch(qTitle: string, qArtist: string, useTrackHints = false) {
		const gen = ++searchGen;
		if (!qTitle && !qArtist) {
			candidates = [];
			searching = false;
			return;
		}
		searching = true;
		try {
			const res = await api.searchLyricsCandidates({
				title: qTitle,
				artist: qArtist,
				album: useTrackHints ? album : undefined,
				duration: useTrackHints ? duration : undefined,
				videoId: useTrackHints ? videoId : undefined
			});
			if (gen !== searchGen) return;
			candidates = res;
			loadedFor = videoId;
		} catch (e) {
			if (gen !== searchGen) return;
			toast.error(`Lyrics search failed: ${e}`);
		} finally {
			if (gen === searchGen) searching = false;
		}
	}

	function handleSearchSubmit(e: SubmitEvent) {
		e.preventDefault();
		const qTitle = titleQuery.trim();
		const qArtist = artistQuery.trim();
		const matchesTrack = qTitle === title.trim() && qArtist === artists.trim();
		void runSearch(qTitle, qArtist, matchesTrack);
	}

	async function applyCandidate(candidate: api.LyricCandidate) {
		if (applyingId) return;
		applyingId = candidate.id;
		try {
			await api.applySelectedLyric({
				videoId,
				lyrics: candidate.lyrics
			});
			toast.success(`Lyrics applied from ${candidate.source}`);
		} catch (e) {
			toast.error(`Failed to apply lyrics: ${e}`);
		} finally {
			applyingId = null;
		}
	}

	function candidateKind(c: api.LyricCandidate): { label: string; cls: string } {
		const hasWords = c.has_words || c.lyrics.lines.some((l) => l.words && l.words.length > 0);
		if (hasWords) {
			return {
				label: 'Synced - Word',
				cls: 'bg-emerald-500/15 text-emerald-400 border-emerald-500/30'
			};
		}
		if (c.synced) {
			return {
				label: 'Synced',
				cls: 'bg-sky-500/15 text-sky-400 border-sky-500/30'
			};
		}
		return {
			label: 'Plain',
			cls: 'bg-muted text-muted-foreground border-border/60'
		};
	}

	function isCurrentCandidate(c: api.LyricCandidate): boolean {
		if (!lyrics) return false;
		return (
			lyrics.source === c.lyrics.source &&
			lyrics.lines.length === c.lyrics.lines.length &&
			(lyrics.lines[0]?.text ?? '') === (c.lyrics.lines[0]?.text ?? '')
		);
	}
</script>

<Popover.Root bind:open>
	<Popover.Trigger
		class="group inline-flex max-w-full min-w-0 cursor-pointer items-center gap-1.5 rounded-full px-2 py-0.5 text-left text-xs text-muted-foreground transition-colors hover:bg-foreground/10 hover:text-foreground data-[state=open]:bg-foreground/10 data-[state=open]:text-foreground"
		title={lyrics?.authors?.length
			? `Synced by ${lyrics.authors.join(', ')} (${lyrics.source}) — click for source & timing`
			: 'Change lyrics source & sync timing'}
	>
		<span class="truncate">{attribution}</span>
		{#if formattedOffset}
			<span class="shrink-0 rounded-full bg-primary/15 px-1.5 py-px text-[10px] font-semibold tabular-nums text-primary">
				{formattedOffset}
			</span>
		{/if}
		<HugeiconsIcon
			icon={ArrowUp01Icon}
			class="size-3 shrink-0 opacity-70 transition-transform group-data-[state=open]:rotate-180"
		/>
	</Popover.Trigger>

	<Popover.Content
		side="top"
		align="start"
		sideOffset={10}
		class="z-[60] w-[22rem] max-w-[calc(100vw-2rem)] gap-0 overflow-hidden rounded-2xl border border-border/70 bg-popover/95 p-0 shadow-2xl backdrop-blur-2xl"
	>
		<!-- Header -->
		<div class="flex items-center justify-between gap-2 border-b border-border/60 px-3.5 py-2.5">
			<div class="min-w-0">
				<p class="text-xs font-semibold text-foreground">Lyrics source</p>
				<p class="truncate text-[11px] text-muted-foreground">
					{#if lyrics?.authors?.length}
						Synced by {lyrics.authors.join(', ')} · {lyrics.source}
					{:else if lyrics?.via}
						{lyrics.source} · via {lyrics.via}
					{:else}
						{title}
					{/if}
				</p>
			</div>
			<button
				type="button"
				onclick={toggleSearch}
				class="flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-full text-muted-foreground transition-colors hover:bg-foreground/10 hover:text-foreground {searchOpen
					? 'bg-foreground/10 text-foreground'
					: ''}"
				title="Search with a different title or artist"
				aria-label="Search lyrics"
			>
				<HugeiconsIcon icon={Search01Icon} class="size-3.5" />
			</button>
		</div>

		<!-- Optional manual search -->
		{#if searchOpen}
			<form
				onsubmit={handleSearchSubmit}
				class="space-y-2 border-b border-border/60 bg-muted/20 px-3.5 py-2.5"
			>
				<div class="grid grid-cols-2 gap-1.5">
					<input
						bind:this={titleInput}
						type="text"
						placeholder="Title..."
						bind:value={titleQuery}
						class="w-full rounded-lg border border-border/70 bg-background/80 px-2.5 py-1.5 text-xs text-foreground focus:outline-none focus:ring-1 focus:ring-primary/60"
					/>
					<input
						type="text"
						placeholder="Artist..."
						bind:value={artistQuery}
						class="w-full rounded-lg border border-border/70 bg-background/80 px-2.5 py-1.5 text-xs text-foreground focus:outline-none focus:ring-1 focus:ring-primary/60"
					/>
				</div>
				<div class="flex justify-end">
					<button
						type="submit"
						disabled={searching}
						class="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-primary px-2.5 py-1 text-[11px] font-semibold text-primary-foreground transition-opacity hover:opacity-90 disabled:opacity-50"
					>
						{#if searching}
							<HugeiconsIcon icon={Loading03Icon} class="size-3 animate-spin" />
							Searching...
						{:else}
							<HugeiconsIcon icon={Search01Icon} class="size-3" />
							Search
						{/if}
					</button>
				</div>
			</form>
		{/if}

		<!-- Candidates list -->
		<div class="max-h-56 overflow-y-auto p-1.5">
			{#if searching && candidates.length === 0}
				<div class="space-y-1.5 p-2">
					{#each [0, 1, 2] as idx (idx)}
						<div class="h-10 animate-pulse rounded-xl bg-muted/60"></div>
					{/each}
				</div>
			{:else if candidates.length === 0}
				<p class="px-3 py-5 text-center text-xs text-muted-foreground">
					No lyrics found across providers. Try editing the title or artist.
				</p>
			{:else}
				{#each candidates as candidate (candidate.id)}
					{@const active = isCurrentCandidate(candidate)}
					{@const kind = candidateKind(candidate)}
					<button
						type="button"
						disabled={applyingId !== null}
						onclick={() => applyCandidate(candidate)}
						class="group flex w-full cursor-pointer items-center gap-2.5 rounded-xl px-2.5 py-2 text-left transition-colors hover:bg-muted/60 disabled:opacity-60 {active
							? 'bg-muted/50'
							: ''}"
					>
						<span
							class="flex size-3.5 shrink-0 items-center justify-center rounded-full border-2 transition-colors {active
								? 'border-primary'
								: 'border-muted-foreground/40 group-hover:border-muted-foreground/70'}"
						>
							{#if active}
								<span class="size-1.5 rounded-full bg-primary"></span>
							{/if}
						</span>
						<span class="min-w-0 flex-1">
							<span class="block truncate text-xs {active ? 'font-semibold text-foreground' : 'font-medium text-foreground/90'}">
								{candidate.source}{#if candidate.lyrics.via}<span class="ml-1 font-normal text-muted-foreground">· via {candidate.lyrics.via}</span>{/if}
							</span>
							{#if candidate.lyrics.authors?.length}
								<span class="block truncate text-[11px] text-primary/90">
									Synced by {candidate.lyrics.authors.join(', ')}
								</span>
							{:else}
								<span class="block truncate text-[11px] text-muted-foreground">
									{candidate.title}{candidate.artist ? ` · ${candidate.artist}` : ''}
								</span>
							{/if}
						</span>
						{#if applyingId === candidate.id}
							<HugeiconsIcon icon={Loading03Icon} class="size-3.5 shrink-0 animate-spin text-primary" />
						{:else}
							<span class="shrink-0 rounded-full border px-1.5 py-0.5 text-[9px] font-semibold uppercase tracking-wide {kind.cls}">
								{kind.label}
							</span>
						{/if}
					</button>
				{/each}
			{/if}
		</div>

		<!-- Timing / Sync control -->
		{#if lyrics?.synced}
			<div class="border-t border-border/60 px-3.5 py-3">
				<div class="mb-2 flex items-center gap-2">
					<HugeiconsIcon icon={Time02Icon} class="size-3.5 shrink-0 text-muted-foreground" />
					<div class="min-w-0 flex-1">
						<p class="text-xs font-medium text-foreground">Sync timing</p>
						<p class="text-[11px] text-muted-foreground">Shift lyrics earlier or later</p>
					</div>
				</div>
				<div class="flex justify-center">
					<LyricsSyncDock />
				</div>
			</div>
		{/if}

		<!-- Contribute link -->
		<div class="border-t border-border/60 p-1.5">
			<button
				type="button"
				onclick={() => {
					open = false;
					goto('/lyrics-editor');
				}}
				class="flex w-full cursor-pointer items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left text-xs text-muted-foreground transition-colors hover:bg-foreground/10 hover:text-foreground"
			>
				<span class="flex items-center gap-2 font-medium">
					<HugeiconsIcon icon={PencilEdit02Icon} class="size-3.5" />
					Missing lyrics? Contribute &amp; sync
				</span>
				<span class="rounded-full border border-primary/30 bg-primary/10 px-1.5 py-0.5 text-[9px] font-semibold text-primary">
					Limusic
				</span>
			</button>
		</div>
	</Popover.Content>
</Popover.Root>
