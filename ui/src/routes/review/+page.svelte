<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import * as api from '$lib/api';
	import { toast } from '$lib/player.svelte';
	import { limusicState, refreshLimusicAccount } from '$lib/limusic.svelte';
	import { Button } from '$lib/components/ui/button';

	let queue = $state<api.LimusicQueueItem[]>([]);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let openRev = $state<api.LimusicRevision | null>(null);
	let liveLyrics = $state<api.Lyrics | null>(null);
	let note = $state('');
	let busy = $state(false);

	function fmtMs(ms?: number): string {
		if (ms === undefined) return '--:--';
		const m = Math.floor(ms / 60000);
		const s = Math.floor((ms % 60000) / 1000);
		return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
	}

	async function loadQueue() {
		loading = true;
		error = null;
		try {
			const res = await api.limusicReviewQueue();
			queue = res.items;
		} catch (e) {
			error = String(e);
		} finally {
			loading = false;
		}
	}

	async function openItem(item: api.LimusicQueueItem) {
		busy = true;
		try {
			await api.limusicReviewClaim(item.revision).catch(() => null);
			const [rev, live] = await Promise.all([
				api.limusicReviewRevision(item.revision),
				api.limusicLiveLyrics(item.video_id).catch(() => null)
			]);
			openRev = rev;
			liveLyrics = live;
			note = '';
		} catch (e) {
			toast.error(`Failed to open revision: ${e}`);
		} finally {
			busy = false;
		}
	}

	async function closeItem() {
		openRev = null;
		liveLyrics = null;
		await api.limusicReviewClaim(null).catch(() => {});
	}

	async function submitVerdict(verdict: 'approve' | 'reject') {
		if (!openRev) return;
		busy = true;
		try {
			await api.limusicReview({
				revision: openRev.revision,
				videoId: openRev.video_id,
				verdict,
				reason: note.trim() || null
			});
			toast.success(verdict === 'approve' ? 'Submission approved!' : 'Submission rejected.');
			openRev = null;
			liveLyrics = null;
			await loadQueue();
		} catch (e) {
			toast.error(`Review action failed: ${e}`);
		} finally {
			busy = false;
		}
	}

	onMount(async () => {
		await refreshLimusicAccount();
		await loadQueue();
	});

	onDestroy(() => {
		if (openRev) api.limusicReviewClaim(null).catch(() => {});
	});
</script>

<div class="mx-auto flex max-w-5xl flex-col gap-5 px-6 py-6">
	<div class="flex flex-wrap items-center justify-between gap-3 border-b border-border/60 pb-4">
		<div>
			<div class="flex items-center gap-2.5">
				<h1 class="font-heading text-2xl font-bold tracking-tight">Lyrics Review Queue</h1>
				<span
					class="rounded-full border border-primary/30 bg-primary/10 px-2.5 py-0.5 text-[11px] font-medium text-primary"
				>
					Powered by Limusic
				</span>
			</div>
			<p class="mt-1 text-xs text-muted-foreground">
				Review community lyric submissions before they go live.
			</p>
		</div>
		<div class="flex items-center gap-2">
			<Button variant="outline" size="sm" onclick={() => goto('/lyrics-editor')}>Lyrics Editor</Button>
			<Button variant="outline" size="sm" onclick={loadQueue} disabled={loading}>Refresh</Button>
		</div>
	</div>

	{#if openRev}
		<div class="space-y-4 rounded-xl border border-border/70 bg-card/70 p-5">
			<div class="flex flex-wrap items-center justify-between gap-3">
				<div>
					<h2 class="text-lg font-bold">{openRev.title}</h2>
					<p class="text-xs text-muted-foreground">
						{openRev.artist} · Revision #{openRev.revision}
						{#if openRev.author} · by @{openRev.author}{/if}
					</p>
				</div>
				<Button variant="ghost" size="sm" onclick={closeItem}>Back to Queue</Button>
			</div>

			<div class="grid gap-4 md:grid-cols-2">
				<div class="rounded-lg border border-border/50 bg-background/50 p-3">
					<h3 class="mb-2 text-xs font-semibold uppercase tracking-wider text-muted-foreground">
						Submitted Lyrics ({openRev.instrumental ? 'Instrumental' : `${openRev.lines.length} lines`})
					</h3>
					<div class="max-h-96 space-y-1 overflow-y-auto text-sm">
						{#if openRev.instrumental}
							<p class="italic text-muted-foreground">Marked as instrumental</p>
						{:else}
							{#each openRev.lines as l, idx (idx)}
								<div class="flex gap-2">
									<span class="w-12 shrink-0 font-mono text-xs text-muted-foreground">{fmtMs(l.time_ms)}</span>
									<span>{l.text}</span>
								</div>
							{/each}
						{/if}
					</div>
				</div>

				<div class="rounded-lg border border-border/50 bg-background/50 p-3">
					<h3 class="mb-2 text-xs font-semibold uppercase tracking-wider text-muted-foreground">
						Current Live Lyrics
					</h3>
					<div class="max-h-96 space-y-1 overflow-y-auto text-sm">
						{#if !liveLyrics}
							<p class="italic text-muted-foreground">No live community lyrics yet.</p>
						{:else if liveLyrics.instrumental}
							<p class="italic text-muted-foreground">Instrumental</p>
						{:else}
							{#each liveLyrics.lines as l, idx (idx)}
								<div class="flex gap-2">
									<span class="w-12 shrink-0 font-mono text-xs text-muted-foreground">{fmtMs(l.time_ms)}</span>
									<span>{l.text}</span>
								</div>
							{/each}
						{/if}
					</div>
				</div>
			</div>

			<div class="flex flex-wrap items-center gap-3 pt-2">
				<input
					type="text"
					bind:value={note}
					placeholder="Optional reviewer note (required when rejecting)…"
					class="min-w-0 flex-1 rounded-lg border border-border/60 bg-background/70 px-3 py-2 text-sm focus:border-primary focus:outline-none"
				/>
				<Button
					variant="destructive"
					size="sm"
					onclick={() => submitVerdict('reject')}
					disabled={busy}
				>
					Reject
				</Button>
				<Button size="sm" onclick={() => submitVerdict('approve')} disabled={busy}>
					Approve
				</Button>
			</div>
		</div>
	{:else if loading}
		<p class="py-12 text-center text-sm text-muted-foreground">Loading review queue…</p>
	{:else if error}
		<div class="rounded-xl border border-border/60 bg-card/50 p-6 text-center space-y-2">
			<p class="text-sm font-medium text-foreground">Review queue unavailable</p>
			<p class="text-xs text-muted-foreground">
				{limusicState.account?.can_review
					? error
					: 'Sign in with a reviewer account in Settings → Lyrics to review community submissions.'}
			</p>
		</div>
	{:else if queue.length === 0}
		<p class="py-12 text-center text-sm text-muted-foreground">No pending lyric submissions in the queue.</p>
	{:else}
		<div class="space-y-2">
			{#each queue as item (item.revision)}
				<button
					type="button"
					onclick={() => openItem(item)}
					class="flex w-full cursor-pointer items-center justify-between rounded-xl border border-border/60 bg-card/50 px-4 py-3 text-left transition-colors hover:bg-card"
				>
					<div class="min-w-0">
						<p class="truncate text-sm font-semibold">{item.title}</p>
						<p class="truncate text-xs text-muted-foreground">
							{item.artist} · Revision #{item.revision}
							{#if item.author} · @{item.author}{/if}
						</p>
					</div>
					<span class="shrink-0 rounded-full bg-muted px-2.5 py-0.5 text-[11px] text-muted-foreground">
						{item.claimed_by ? `Claimed by @${item.claimed_by}` : 'Open'}
					</span>
				</button>
			{/each}
		</div>
	{/if}
</div>
