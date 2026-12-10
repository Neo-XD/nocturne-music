<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import * as api from '$lib/api';
	import { playback, toast } from '$lib/player.svelte';
	import { limusicState, refreshLimusicAccount } from '$lib/limusic.svelte';
	import { Button } from '$lib/components/ui/button';

	interface EditableLine {
		id: number;
		time_ms: number | null;
		text: string;
	}

	let lines = $state<EditableLine[]>([]);
	let selectedIdx = $state(0);
	let instrumental = $state(false);
	let baseRevision = $state<number | null>(null);
	let rawPaste = $state('');
	let showPaste = $state(false);
	let loading = $state(false);
	let submitting = $state(false);
	let nextId = 1;

	function fmtMs(ms: number | null): string {
		if (ms === null || ms < 0) return '--:--.--';
		const m = Math.floor(ms / 60000);
		const s = Math.floor((ms % 60000) / 1000);
		const cs = Math.floor((ms % 1000) / 10);
		return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}.${String(cs).padStart(2, '0')}`;
	}

	async function loadForCurrentTrack() {
		const now = playback.now;
		if (!now) return;
		loading = true;
		try {
			const [liveRev, liveLyrics, localLyrics] = await Promise.all([
				api.limusicLiveRevision(now.videoId).catch(() => null),
				api.limusicLiveLyrics(now.videoId).catch(() => null),
				api
					.getLyrics({
						videoId: now.videoId,
						title: now.title,
						artists: now.artists
					})
					.catch(() => null)
			]);
			baseRevision = liveRev;
			const src = liveLyrics ?? localLyrics;
			if (src) {
				instrumental = src.instrumental;
				lines = src.lines.map((l) => ({
					id: nextId++,
					time_ms: l.time_ms ?? null,
					text: l.text
				}));
			} else {
				instrumental = false;
				lines = [{ id: nextId++, time_ms: null, text: '' }];
			}
			selectedIdx = 0;
		} finally {
			loading = false;
		}
	}

	onMount(() => {
		refreshLimusicAccount();
		loadForCurrentTrack();
	});

	function stampCurrent() {
		if (!lines.length || selectedIdx < 0 || selectedIdx >= lines.length) return;
		lines[selectedIdx].time_ms = Math.max(0, Math.round(playback.position * 1000));
		if (selectedIdx + 1 < lines.length) selectedIdx += 1;
	}

	function nudge(idx: number, deltaMs: number) {
		const cur = lines[idx].time_ms ?? 0;
		lines[idx].time_ms = Math.max(0, cur + deltaMs);
	}

	function seekLine(idx: number) {
		selectedIdx = idx;
		const ms = lines[idx].time_ms;
		if (ms !== null) {
			api.seek(ms / 1000).catch(() => {});
		}
	}

	function addLineAfter(idx: number) {
		lines.splice(idx + 1, 0, { id: nextId++, time_ms: null, text: '' });
		selectedIdx = idx + 1;
	}

	function removeLine(idx: number) {
		lines.splice(idx, 1);
		if (selectedIdx >= lines.length) selectedIdx = Math.max(0, lines.length - 1);
	}

	function applyPaste() {
		const parsed = rawPaste
			.split(/\r?\n/)
			.map((l) => l.trim())
			.filter(Boolean);
		if (!parsed.length) return;
		lines = parsed.map((text) => ({ id: nextId++, time_ms: null, text }));
		selectedIdx = 0;
		rawPaste = '';
		showPaste = false;
	}

	async function submit() {
		const now = playback.now;
		if (!now) {
			toast.error('Play a track first to submit lyrics.');
			return;
		}
		submitting = true;
		try {
			const payloadLines: api.LyricLine[] = instrumental
				? []
				: lines
						.filter((l) => l.text.trim().length > 0)
						.map((l) => ({
							time_ms: l.time_ms ?? undefined,
							text: l.text.trim()
						}));
			const res = await api.limusicSubmit({
				video_id: now.videoId,
				title: now.title,
				artist: now.artists,
				duration_ms: playback.duration > 0 ? Math.round(playback.duration * 1000) : null,
				lines: payloadLines,
				base_revision: baseRevision,
				instrumental
			});
			if (res.ok) {
				toast.success(
					res.status === 'live'
						? 'Lyrics published live! Thank you for contributing.'
						: 'Lyrics submitted for community review!'
				);
				refreshLimusicAccount();
			} else {
				toast.error(`Submission rejected: ${res.error || res.detail || 'unknown error'}`);
			}
		} catch (e) {
			toast.error(`Submit failed: ${e}`);
		} finally {
			submitting = false;
		}
	}
</script>

<div class="mx-auto flex max-w-4xl flex-col gap-5 px-6 py-6">
	<div class="flex flex-wrap items-center justify-between gap-3 border-b border-border/60 pb-4">
		<div>
			<div class="flex items-center gap-2.5">
				<h1 class="font-heading text-2xl font-bold tracking-tight">Lyrics Editor</h1>
				<span
					class="rounded-full border border-primary/30 bg-primary/10 px-2.5 py-0.5 text-[11px] font-medium text-primary"
				>
					Powered by Limusic
				</span>
			</div>
			<p class="mt-1 text-xs text-muted-foreground">
				{#if playback.now}
					Editing <strong>{playback.now.title}</strong> — {playback.now.artists}
				{:else}
					Start playing a track in Nocturne to sync and contribute its lyrics.
				{/if}
			</p>
		</div>
		<div class="flex items-center gap-2">
			{#if limusicState.account?.can_review}
				<Button variant="outline" size="sm" onclick={() => goto('/review')}>Review Queue</Button>
			{/if}
			<Button variant="outline" size="sm" onclick={loadForCurrentTrack} disabled={!playback.now || loading}>
				Reload Track
			</Button>
			<Button variant="outline" size="sm" onclick={() => (showPaste = !showPaste)}>
				Paste Text
			</Button>
			<Button size="sm" onclick={submit} disabled={!playback.now || submitting}>
				{submitting ? 'Submitting…' : 'Submit Lyrics'}
			</Button>
		</div>
	</div>

	{#if showPaste}
		<div class="rounded-xl border border-border/70 bg-card/70 p-4 space-y-3">
			<textarea
				bind:value={rawPaste}
				rows={6}
				placeholder="Paste plain lyrics (one line per row)..."
				class="w-full rounded-lg border border-border/60 bg-background/70 p-3 text-sm focus:border-primary focus:outline-none"
			></textarea>
			<div class="flex justify-end gap-2">
				<Button variant="ghost" size="sm" onclick={() => (showPaste = false)}>Cancel</Button>
				<Button size="sm" onclick={applyPaste}>Replace Lines</Button>
			</div>
		</div>
	{/if}

	<div class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border/60 bg-card/60 px-4 py-3">
		<div class="flex items-center gap-3">
			<Button size="sm" variant="default" onclick={stampCurrent} disabled={!playback.now || instrumental}>
				Stamp Line #{selectedIdx + 1} ({fmtMs(Math.round(playback.position * 1000))})
			</Button>
			<label class="flex items-center gap-2 text-xs text-muted-foreground cursor-pointer">
				<input type="checkbox" bind:checked={instrumental} class="accent-primary" />
				Mark track as instrumental
			</label>
		</div>
		<span class="text-xs text-muted-foreground">
			{limusicState.handle ? `Signed in as @${limusicState.handle}` : 'Contributing anonymously'}
		</span>
	</div>

	{#if loading}
		<p class="py-8 text-center text-sm text-muted-foreground">Loading lyrics…</p>
	{:else if instrumental}
		<div class="rounded-xl border border-border/60 bg-card/50 p-8 text-center text-sm text-muted-foreground">
			This track is marked as instrumental. Click <strong>Submit Lyrics</strong> to save.
		</div>
	{:else}
		<div class="space-y-1.5 pb-12">
			{#each lines as line, i (line.id)}
				<div
					class="flex items-center gap-2 rounded-lg border px-3 py-1.5 transition-colors {selectedIdx === i
						? 'border-primary/60 bg-primary/10'
						: 'border-border/40 bg-card/40 hover:bg-card/70'}"
				>
					<button
						type="button"
						onclick={() => seekLine(i)}
						class="w-20 shrink-0 cursor-pointer rounded bg-muted/60 px-1.5 py-1 font-mono text-xs text-foreground hover:bg-muted"
						title="Seek to timestamp"
					>
						{fmtMs(line.time_ms)}
					</button>
					<button
						type="button"
						onclick={() => nudge(i, -100)}
						class="cursor-pointer rounded px-1.5 py-0.5 text-[11px] text-muted-foreground hover:bg-muted hover:text-foreground"
						title="-100ms"
					>
						-0.1s
					</button>
					<button
						type="button"
						onclick={() => nudge(i, 100)}
						class="cursor-pointer rounded px-1.5 py-0.5 text-[11px] text-muted-foreground hover:bg-muted hover:text-foreground"
						title="+100ms"
					>
						+0.1s
					</button>
					<input
						type="text"
						bind:value={line.text}
						onfocus={() => (selectedIdx = i)}
						placeholder="Lyric line…"
						class="min-w-0 flex-1 bg-transparent text-sm text-foreground focus:outline-none"
					/>
					<button
						type="button"
						onclick={() => addLineAfter(i)}
						class="cursor-pointer rounded px-1.5 py-0.5 text-xs text-muted-foreground hover:bg-muted hover:text-foreground"
						title="Insert line below"
					>
						+
					</button>
					<button
						type="button"
						onclick={() => removeLine(i)}
						class="cursor-pointer rounded px-1.5 py-0.5 text-xs text-muted-foreground hover:bg-destructive/15 hover:text-destructive"
						title="Delete line"
					>
						×
					</button>
				</div>
			{/each}
		</div>
	{/if}
</div>
