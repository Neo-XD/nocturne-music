<script lang="ts">
	import { untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import * as api from '$lib/api';
	import { toast } from '$lib/player.svelte';

	let {
		open = $bindable(false),
		videoId,
		initialTitle = '',
		initialArtist = '',
		album,
		duration
	}: {
		open: boolean;
		videoId: string;
		initialTitle?: string;
		initialArtist?: string;
		album?: string;
		duration?: number;
	} = $props();

	let titleQuery = $state('');
	let artistQuery = $state('');
	let searching = $state(false);
	let candidates = $state<api.LyricCandidate[]>([]);
	let selectedCandidate = $state<api.LyricCandidate | null>(null);
	let applying = $state(false);
	let wasOpen = false;
	let searchGeneration = 0;

	$effect(() => {
		const isOpen = open;
		if (isOpen === wasOpen) return;
		wasOpen = isOpen;

		// Only `open` is tracked. Query initialization and the initial search must not make the
		// editable fields dependencies of this effect, or typing resets them to the initial props.
		untrack(() => {
			if (!isOpen) {
				if (searching) invalidateSearch();
				return;
			}

			const title = initialTitle;
			const artist = initialArtist;
			titleQuery = title;
			artistQuery = artist;
			candidates = [];
			selectedCandidate = null;
			if (title || artist) {
				void search(title.trim(), artist.trim());
			}
		});
	});

	function invalidateSearch() {
		searchGeneration += 1;
		searching = false;
	}

	function closeModal() {
		invalidateSearch();
		open = false;
	}

	function handleSearch() {
		const title = titleQuery.trim();
		const artist = artistQuery.trim();
		return search(title, artist);
	}

	async function search(title: string, artist: string) {
		const generation = ++searchGeneration;
		const matchesCurrentTrack =
			title === initialTitle.trim() && artist === initialArtist.trim();
		// Album, duration, and video ID describe the currently playing track. Once the user edits
		// title or artist they become stale ranking hints and must not bias discovery results.
		const requestAlbum = matchesCurrentTrack ? album : undefined;
		const requestDuration = matchesCurrentTrack ? duration : undefined;
		const requestVideoId = matchesCurrentTrack ? videoId : undefined;
		candidates = [];
		selectedCandidate = null;
		if (!title && !artist) {
			searching = false;
			return;
		}
		searching = true;
		try {
			const res = await api.searchLyricsCandidates({
				title,
				artist,
				album: requestAlbum,
				duration: requestDuration,
				videoId: requestVideoId
			});
			if (generation !== searchGeneration) return;
			candidates = res;
			if (res.length > 0) {
				selectedCandidate = res[0];
			} else {
				selectedCandidate = null;
			}
		} catch (e) {
			if (generation !== searchGeneration) return;
			toast.error(`Search error: ${e}`);
		} finally {
			if (generation === searchGeneration) searching = false;
		}
	}

	async function applyCandidate(candidate: api.LyricCandidate) {
		applying = true;
		try {
			await api.applySelectedLyric({
				videoId,
				lyrics: candidate.lyrics
			});
			toast.success(`Lyrics applied from ${candidate.source}`);
			closeModal();
		} catch (e) {
			toast.error(`Failed to apply lyrics: ${e}`);
		} finally {
			applying = false;
		}
	}

	function handleKeyDown(e: KeyboardEvent) {
		if (e.key === 'Escape' && open) {
			closeModal();
		}
	}
</script>

<svelte:window onkeydown={handleKeyDown} />

{#if open}
	<div
		class="fixed inset-0 z-[95] flex items-center justify-center p-4 animate-in fade-in duration-200"
	>
		<button
			type="button"
			class="fixed inset-0 bg-black/60 backdrop-blur-sm cursor-default"
			onclick={closeModal}
			aria-label="Close modal"
		></button>





		<div
			class="relative flex flex-col w-full max-w-3xl max-h-[85vh] rounded-2xl bg-card border border-border shadow-2xl overflow-hidden z-10"

		>
			<!-- Header -->
			<div class="flex items-center justify-between px-6 py-4 border-b border-border/40">
				<div>
					<h2 class="text-lg font-bold tracking-tight text-foreground flex items-center gap-2">
						<svg class="w-5 h-5 text-primary" fill="none" viewBox="0 0 24 24" stroke="currentColor">
							<path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 19V6l12-3v13M9 19c0 1.105-1.343 2-3 2s-3-.895-3-2 1.343-2 3-2 3 .895 3 2zm12-3c0 1.105-1.343 2-3 2s-3-.895-3-2 1.343-2 3-2 3 .895 3 2zM9 10l12-3" />
						</svg>
						Lyrics Selector
					</h2>
					<p class="text-xs text-muted-foreground mt-0.5">
						Search and select synced or unsynced lyrics across providers
					</p>
				</div>
				<button
					onclick={closeModal}
					class="p-1.5 rounded-full hover:bg-foreground/10 text-muted-foreground hover:text-foreground transition-colors"
					aria-label="Close"
				>
					<svg class="w-5 h-5" fill="none" viewBox="0 0 24 24" stroke="currentColor">
						<path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12" />
					</svg>
				</button>
			</div>

			<!-- Search Bar -->
			<div class="p-4 border-b border-border/30 bg-muted/20 flex flex-wrap gap-3 items-center">
				<div class="flex-1 min-w-[180px]">
					<input
						type="text"
						placeholder="Track title..."
						bind:value={titleQuery}
						onkeydown={(e) => e.key === 'Enter' && handleSearch()}
						class="w-full px-3 py-2 text-sm rounded-lg bg-background border border-border focus:outline-none focus:ring-2 focus:ring-primary/40 text-foreground"
					/>
				</div>
				<div class="flex-1 min-w-[180px]">
					<input
						type="text"
						placeholder="Artist name..."
						bind:value={artistQuery}
						onkeydown={(e) => e.key === 'Enter' && handleSearch()}
						class="w-full px-3 py-2 text-sm rounded-lg bg-background border border-border focus:outline-none focus:ring-2 focus:ring-primary/40 text-foreground"
					/>
				</div>
				<button
					onclick={handleSearch}
					disabled={searching}
					class="px-4 py-2 rounded-lg bg-primary text-primary-foreground text-sm font-medium hover:bg-primary/90 transition-colors disabled:opacity-50 flex items-center gap-2"
				>
					{#if searching}
						<svg class="animate-spin w-4 h-4" viewBox="0 0 24 24" fill="none">
							<circle class="opacity-25" cx="12" cy="12" r="10" stroke="currentColor" stroke-width="4"></circle>
							<path class="opacity-75" fill="currentColor" d="M4 12a8 8 0 018-8v8H4z"></path>
						</svg>
						Searching...
					{:else}
						Search
					{/if}
				</button>
			</div>

			<!-- Main Split View -->
			<div class="flex-1 flex min-h-[350px] overflow-hidden">
				<!-- Candidate List -->
				<div class="w-1/2 border-r border-border/40 overflow-y-auto p-3 space-y-2">
					{#if searching}
						<div class="p-8 text-center text-sm text-muted-foreground flex flex-col items-center gap-3">
							<svg class="animate-spin w-6 h-6 text-primary" viewBox="0 0 24 24" fill="none">
								<circle class="opacity-25" cx="12" cy="12" r="10" stroke="currentColor" stroke-width="4"></circle>
								<path class="opacity-75" fill="currentColor" d="M4 12a8 8 0 018-8v8H4z"></path>
							</svg>
							Searching lyric providers...
						</div>
					{:else if candidates.length === 0}
						<div class="p-8 text-center text-sm text-muted-foreground">
							No lyrics found. Try tweaking the title or artist name above.
						</div>
					{:else}
						{#each candidates as candidate, i (i)}
							{@const isSelected = selectedCandidate === candidate}
							<button
								type="button"
								onclick={() => (selectedCandidate = candidate)}
								class="w-full text-left p-3 rounded-xl border transition-all {isSelected
									? 'bg-primary/10 border-primary/40 shadow-sm'
									: 'bg-background/40 border-border/40 hover:bg-muted/30'}"
							>
								<div class="flex items-center justify-between gap-2">
									<span class="font-medium text-sm text-foreground truncate">
										{candidate.title || (candidate.artist ? 'Title not supplied' : 'Metadata not supplied by provider')}
									</span>
									<span class="text-[11px] px-2 py-0.5 rounded-full font-semibold shrink-0 {candidate.source.includes('BetterLyrics') ? 'bg-purple-500/20 text-purple-300 border border-purple-500/30' : 'bg-primary/20 text-primary border border-primary/30'}">
										{candidate.source}
									</span>
								</div>
								<div class="text-xs text-muted-foreground truncate mt-0.5">
									{#if candidate.lyrics.authors?.length}<span class="text-primary/90 font-medium">Synced by {candidate.lyrics.authors.join(', ')}</span>{:else}{candidate.artist || (candidate.title ? 'Artist not supplied' : 'Exact lookup result')}{/if}
								</div>
								<div class="mt-2 flex items-center gap-1.5 flex-wrap text-[10px]">
									{#if candidate.has_words}
										<span class="px-1.5 py-0.5 rounded bg-emerald-500/20 text-emerald-400 border border-emerald-500/30 font-medium">
											Synced - Word
										</span>
									{/if}
									{#if candidate.synced}
										<span class="px-1.5 py-0.5 rounded bg-emerald-500/20 text-emerald-300 font-medium">
											Synced
										</span>
									{:else}
										<span class="px-1.5 py-0.5 rounded bg-muted text-muted-foreground">
											Plain text
										</span>
									{/if}
									<span class="text-muted-foreground ml-auto">
										{candidate.lyrics.lines.length} lines
									</span>
								</div>
							</button>
						{/each}
					{/if}
				</div>

				<!-- Preview Panel -->
				<div class="w-1/2 flex flex-col bg-background/50 overflow-hidden">
					{#if selectedCandidate}
						<div class="p-3 border-b border-border/30 flex items-center justify-between bg-muted/20">
							<div>
								<span class="text-xs font-semibold text-foreground">Preview: {selectedCandidate.source}</span>
								<p class="text-[11px] text-muted-foreground">{selectedCandidate.lyrics.lines.length} lines{#if selectedCandidate.lyrics.authors?.length} · Synced by {selectedCandidate.lyrics.authors.join(', ')}{/if}</p>
							</div>
							<button
								onclick={() => applyCandidate(selectedCandidate!)}
								disabled={applying}
								class="px-3 py-1.5 rounded-lg bg-primary text-primary-foreground text-xs font-medium hover:bg-primary/90 transition-colors disabled:opacity-50 flex items-center gap-1.5"
							>
								{#if applying}
									Applying...
								{:else}
									<svg class="w-3.5 h-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor">
										<path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7" />
									</svg>
									Use these lyrics
								{/if}
							</button>
						</div>
						<div class="flex-1 overflow-y-auto p-4 font-mono text-xs space-y-1.5 text-foreground/80 leading-relaxed">
							{#each selectedCandidate.lyrics.lines as line, idx (idx)}
								<div class="flex gap-2">
									{#if line.time_ms !== undefined}
										<span class="text-muted-foreground/60 select-none text-[10px] w-12 shrink-0">
											{Math.floor(line.time_ms / 60000)}:{String(Math.floor((line.time_ms % 60000) / 1000)).padStart(2, '0')}
										</span>
									{/if}
									<span class={line.words?.length ? 'text-foreground' : ''}>
										{line.text || '♪'}
									</span>
								</div>
							{/each}
						</div>
					{:else}
						<div class="flex-1 flex items-center justify-center text-xs text-muted-foreground p-6 text-center">
							Select a candidate on the left to preview lyrics
						</div>
					{/if}
				</div>
			</div>

			<!-- Footer -->
			<div class="px-6 py-3 border-t border-border/40 flex justify-between items-center text-xs text-muted-foreground bg-muted/10">
				<button
					type="button"
					onclick={() => {
						closeModal();
						goto('/lyrics-editor');
					}}
					class="inline-flex items-center gap-2 rounded-lg border border-border/60 bg-background/60 px-3 py-1.5 text-xs font-medium text-foreground transition-colors hover:bg-muted"
				>
					<span>Missing lyrics? Contribute &amp; sync</span>
					<span class="rounded-full border border-primary/30 bg-primary/10 px-1.5 py-0.5 text-[10px] font-medium text-primary">
						Powered by Limusic
					</span>
				</button>
				<button
					onclick={closeModal}
					class="px-3 py-1.5 rounded-lg hover:bg-foreground/10 text-foreground transition-colors font-medium"
				>
					Close
				</button>
			</div>
		</div>
	</div>
{/if}
