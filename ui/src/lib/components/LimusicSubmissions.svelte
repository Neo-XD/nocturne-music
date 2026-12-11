<script lang="ts">
	import { untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { HugeiconsIcon } from '@hugeicons/svelte';
	import { PencilEdit02Icon, Refresh01Icon } from '@hugeicons/core-free-icons';
	import { Button } from '$lib/components/ui/button';
	import * as api from '$lib/api';
	import {
		getLocalSubmissions,
		saveLocalSubmissions,
		limusic,
		notesRead,
		type LimusicSubmissionRecord,
		type SubmissionStatus
	} from '$lib/limusic.svelte';
	import { ui } from '$lib/player.svelte';
	import { ago, coverOf } from '$lib/review';
	import { currentLocale } from '$lib/i18n.svelte';

	let { group, label }: { group: string; label: string } = $props();

	interface DisplaySubmission {
		key: string;
		videoId: string;
		title: string;
		artist: string;
		revision: number;
		at: number;
		status: SubmissionStatus;
		reason: string | null;
		unread: boolean;
	}

	let items = $state<DisplaySubmission[]>([]);
	let loading = $state(false);
	let now = $state(Math.floor(Date.now() / 1000));
	let seq = 0;

	async function load(mine: number) {
		loading = true;
		now = Math.floor(Date.now() / 1000);
		try {
			const [notes, local] = await Promise.all([
				limusic.signedIn ? api.limusicNotes().catch(() => [] as api.LimusicNote[]) : Promise.resolve([] as api.LimusicNote[]),
				Promise.resolve(getLocalSubmissions())
			]);
			if (mine !== seq) return;

			if (notes[0]?.unread) {
				api.limusicNotesSeen(notes[0].id)
					.then(() => mine === seq && notesRead())
					.catch(() => {});
			}

			// Reconcile pending local submissions against live revision & rejection endpoints.
			let localChanged = false;
			const updatedLocal: LimusicSubmissionRecord[] = await Promise.all(
				local.map(async (entry) => {
					if (entry.status !== 'pending') return entry;
					const matchedNote = notes.find(
						(n) => n.revision === entry.revision || (n.video_id === entry.videoId && n.at >= entry.submittedAt - 5)
					);
					if (matchedNote) {
						localChanged = true;
						const nextStatus: SubmissionStatus =
							matchedNote.verdict === 'reject'
								? 'rejected'
								: matchedNote.verdict === 'takedown'
									? 'takedown'
									: matchedNote.fixed
										? 'fixed'
										: 'approved';
						return { ...entry, status: nextStatus, reason: matchedNote.reason };
					}
					const [rej, liveRev] = await Promise.all([
						api.limusicMyRejection(entry.videoId).catch(() => null),
						api.limusicLiveRevision(entry.videoId).catch(() => null)
					]);
					if (rej && rej.revision >= entry.revision) {
						localChanged = true;
						return { ...entry, status: 'rejected' as const, reason: rej.reason };
					}
					if (liveRev !== null && liveRev >= entry.revision) {
						localChanged = true;
						return { ...entry, status: 'published' as const };
					}
					return entry;
				})
			);
			if (mine !== seq) return;
			if (localChanged) saveLocalSubmissions(updatedLocal);

			// Merge server notes and local submissions without duplicates.
			const byKey = new Map<string, DisplaySubmission>();
			for (const n of notes) {
				const status: SubmissionStatus =
					n.verdict === 'reject'
						? 'rejected'
						: n.verdict === 'takedown'
							? 'takedown'
							: n.fixed
								? 'fixed'
								: 'approved';
				const k = `${n.video_id}:${n.revision}`;
				byKey.set(k, {
					key: k,
					videoId: n.video_id,
					title: n.title,
					artist: n.artist,
					revision: n.revision,
					at: n.at,
					status,
					reason: n.reason,
					unread: n.unread
				});
			}
			for (const l of updatedLocal) {
				const k = `${l.videoId}:${l.revision}`;
				if (!byKey.has(k)) {
					byKey.set(k, {
						key: k,
						videoId: l.videoId,
						title: l.title,
						artist: l.artist,
						revision: l.revision,
						at: l.submittedAt,
						status: l.status,
						reason: l.reason ?? null,
						unread: false
					});
				}
			}

			items = Array.from(byKey.values()).sort((a, b) => b.at - a.at);
		} finally {
			if (mine === seq) loading = false;
		}
	}

	$effect(() => {
		void limusic.signedIn;
		void limusic.handle;
		untrack(() => {
			const mine = ++seq;
			void load(mine);
		});
	});

	function badge(status: SubmissionStatus): { text: string; cls: string } {
		switch (status) {
			case 'pending':
				return { text: 'Pending review', cls: 'bg-amber-500/15 text-amber-500 border border-amber-500/30' };
			case 'published':
				return { text: 'Live', cls: 'bg-emerald-500/15 text-emerald-500 border border-emerald-500/30' };
			case 'approved':
				return { text: 'Approved', cls: 'bg-emerald-500/15 text-emerald-500 border border-emerald-500/30' };
			case 'fixed':
				return { text: 'Approved with fixes', cls: 'bg-primary/15 text-primary border border-primary/30' };
			case 'rejected':
				return { text: 'Rejected', cls: 'bg-destructive/15 text-destructive border border-destructive/30' };
			case 'takedown':
				return { text: 'Taken down', cls: 'bg-destructive/15 text-destructive border border-destructive/30' };
		}
	}

	function openInEditor(item: DisplaySubmission) {
		limusic.openingDraft = {
			videoId: item.videoId,
			title: item.title,
			artists: item.artist,
			thumbnail: coverOf(item.videoId) ?? undefined
		};
		ui.settingsOpen = false;
		goto('/lyrics-editor');
	}
</script>

<section class={group}>
	<div class="mb-2 flex items-center justify-between px-1">
		<h3 class="{label} mb-0">My Submissions &amp; Moderation Status</h3>
		<button
			type="button"
			onclick={() => load(++seq)}
			disabled={loading}
			class="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] font-medium text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-50 cursor-pointer"
		>
			<HugeiconsIcon icon={Refresh01Icon} class="size-3 {loading ? 'animate-spin' : ''}" />
			{loading ? 'Checking…' : 'Refresh'}
		</button>
	</div>

	<div data-settings-card class="divide-y divide-border/60 overflow-hidden rounded-xl border border-border/60 bg-card/80 dark:bg-card/65 backdrop-blur-md shadow-xs">
		{#if items.length === 0}
			<div class="px-4 py-4 text-xs text-muted-foreground">
				{loading
					? 'Checking submission status…'
					: 'No submissions tracked yet. Sync and submit a song in the Lyrics Editor to track its moderation status here.'}
			</div>
		{:else}
			{#each items as item (item.key)}
				{@const b = badge(item.status)}
				{@const cover = coverOf(item.videoId)}
				<div class="flex items-start gap-3 px-4 py-3">
					{#if cover}
						<img src={cover} alt="" class="size-10 shrink-0 rounded-md object-cover" draggable="false" loading="lazy" />
					{/if}
					<div class="min-w-0 flex-1">
						<div class="flex flex-wrap items-center gap-x-2 gap-y-1">
							{#if item.unread}
								<span class="size-1.5 shrink-0 rounded-full bg-primary"></span>
							{/if}
							<span class="truncate text-sm font-semibold">{item.title}</span>
							<span class="truncate text-xs text-muted-foreground">{item.artist}</span>
							<span class="rounded-full px-2 py-px text-[10px] font-semibold {b.cls}">{b.text}</span>
							<span class="ml-auto text-[11px] text-muted-foreground">{ago(item.at, now, currentLocale.id)}</span>
						</div>
						{#if item.reason}
							<p class="mt-1 text-xs leading-relaxed text-foreground/85">“{item.reason}”</p>
						{:else if item.status === 'pending'}
							<p class="mt-1 text-xs text-muted-foreground">Waiting for a Limusic reviewer to approve this revision (#{item.revision}).</p>
						{/if}
					</div>
					<Button
						variant="ghost"
						size="icon-sm"
						class="shrink-0 text-muted-foreground hover:text-foreground"
						onclick={() => openInEditor(item)}
						title="Open in Lyrics Editor"
						aria-label="Open in Lyrics Editor"
					>
						<HugeiconsIcon icon={PencilEdit02Icon} class="size-3.5" />
					</Button>
				</div>
			{/each}
		{/if}
	</div>
</section>
