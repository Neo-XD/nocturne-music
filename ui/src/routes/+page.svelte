<script lang="ts">
	import { onMount } from 'svelte';
	import { fade } from 'svelte/transition';
	import { goto } from '$app/navigation';
	import { HugeiconsIcon } from '@hugeicons/svelte';
	import {
		ArrowUpBigIcon,
		MusicNote01Icon,
		ArrowLeft01Icon,
		ArrowRight01Icon,
		DashboardSquareEditIcon
	} from '@hugeicons/core-free-icons';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import { Button } from '$lib/components/ui/button';
	import MediaCardSkeleton from '$lib/components/MediaCardSkeleton.svelte';
	import ErrorState from '$lib/components/ErrorState.svelte';
	import HomeHero from '$lib/components/HomeHero.svelte';
	import Shortcuts from '$lib/components/Shortcuts.svelte';
	import RecentRail from '$lib/components/RecentRail.svelte';
	import Shelf from '$lib/components/Shelf.svelte';
	import ForgottenFavourites from '$lib/components/ForgottenFavourites.svelte';
	import FamiliarArtists from '$lib/components/FamiliarArtists.svelte';
	import HomeLayoutDialog from '$lib/components/HomeLayoutDialog.svelte';
	import TrackRowSkeleton from '$lib/components/TrackRowSkeleton.svelte';
	import * as api from '$lib/api';
	import type { BrowseItem, HomeChip, HomePage, HomeSection } from '$lib/api';
	import {
		auth,
		library,
		noteHomeSections,
		personal,
		playback,
		seedOnRepeatPick,
		toast
	} from '$lib/player.svelte';
	import {
		arrangeSections,
		freshen,
		hiddenSections,
		interleave,
		recentItems,
		topArtists
	} from '$lib/personal';
	import { getCached, putCached } from '$lib/pagecache';

	const FORGOTTEN_KEY = 'home:forgotten';

	let home = $state<HomePage | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);
	// The mood chips + which one is active. Kept out of `home` so the row survives a filter switch's
	// loading state (every home response carries the same chips anyway). Nocturne is music-only.
	let chips = $state<HomeChip[]>([]);
	let selected = $state<string | null>(null);
	let loadingMore = $state(false);
	let moreError = $state(false);
	// Anything already on the Shortcuts grid is dropped: a shortcut is something you play, so the two
	// lists otherwise converge on the same handful of items and the top of home shows them twice in
	// two different shapes. Recents earn their space by being what Shortcuts *isn't*. Nine survivors
	// = three full columns; the window is generous because most of it gets filtered away.
	const pinned = $derived(new Set(personal.picks.map((p) => p.id)));
	// Same snapshot problem as the Shortcuts tiles: the stored card is what it looked like when it
	// was last played from, so the live library row wins where there is one (#67).
	const recent = $derived(
		recentItems(personal, 100)
			.filter((r) => !pinned.has(r.id))
			.slice(0, 9)
			.map((r) => freshen(r, library.items))
	);

	// Outlined at rest, filled with the accent when on. Grey-on-grey pills that go black when
	// selected are YouTube Music's chip row exactly, and they carry no colour of the app at all;
	// this way the one active filter is the only saturated thing above the feed.
	const chipClass = (active: boolean) =>
		`shrink-0 cursor-pointer rounded-full border px-3.5 py-1.5 text-sm font-medium transition-colors ${
			active
				? 'border-primary bg-primary text-primary-foreground'
				: 'border-border text-muted-foreground hover:border-foreground/25 hover:text-foreground'
		}`;

	// "Forgotten favourites" is pulled out of the feed and rendered as a list above it (see the
	// markup) — the shelf's cards say nothing about a song, and this one is meant to be read.
	// Songs only: if YouTube ever fills that shelf with something else, it stays a normal card row.
	const isForgotten = (s: HomeSection) =>
		/forgotten/i.test(s.title) && s.items.some((i) => i.kind === 'song');
	// Held separately from `home`, not derived from it: YouTube sends the shelf a page or two into the
	// feed, so it survives the revalidating `home = fresh` that drops back to page one, and a revisit
	// reads it from the cache instead of walking continuations again.
	let forgotten = $state<HomeSection | null>(null);
	let seeking = $state(false); // walking continuations to find it — the slot shows a skeleton
	const feed = $derived(home?.sections.filter((s) => !isForgotten(s)) ?? []);

	// --- the arrangement the user set in the Edit modal (personal.ts) ---------------------------
	// The two sections the app builds itself get reserved keys — a YouTube shelf title can't start
	// with "@" — so they keep their slot even before (or without) any content to show.
	const SHORTCUTS = '@shortcuts';
	const RECENT = '@recent';
	const FAMILIAR = '@familiar';
	const FORGOTTEN = '@forgotten';
	type Block =
		| { id: string; key: string; title: string; shelf?: undefined }
		| { id: string; key: string; title: string; shelf: HomeSection };
	let editing = $state(false);
	const hidden = $derived(hiddenSections(personal));
	/**
	 * Every section home can show, in the user's order, hidden ones included — the modal lists those
	 * to offer them back. Shelves are keyed on their title (all YouTube gives us that survives a
	 * restart) but rendered under a positional id, because a feed walked far enough does repeat one.
	 */
	const blocks = $derived.by(() => {
		const local: Block[] = selected
			? [] // a mood feed is the chip's: neither of ours belongs in it
			: [
					{ id: SHORTCUTS, key: SHORTCUTS, title: 'Shortcuts' },
					{ id: RECENT, key: RECENT, title: 'Jump back in' },
					{ id: FAMILIAR, key: FAMILIAR, title: 'Familiar Artists' },
					{ id: FORGOTTEN, key: FORGOTTEN, title: 'Forgotten favourites' }
				];
		const shelves = feed.map((s, i) => ({
			id: `${i}:${s.title}`,
			key: s.title,
			title: s.title,
			shelf: s
		}));
		return arrangeSections([...local, ...shelves], personal);
	});
	const visible = $derived(blocks.filter((b) => !hidden.has(b.key)));
	/**
	 * What the Edit modal lists. Not `blocks`: the feed arrives a page at a time, so `blocks` holds
	 * only the shelves scrolled to so far, and the modal showed five rows before a scroll and
	 * fifteen after one. Every shelf home has ever rendered is remembered (`noteSections`), and the
	 * ones this visit hasn't fetched yet are listed alongside the loaded ones — a section can be
	 * hidden or moved before the page has got to it, which is the whole point of the modal.
	 *
	 * Kept apart from `blocks` deliberately: these carry no shelf, so they must never reach the
	 * feed's renderer. Unranked ones sort to the end, since where they belong is exactly what
	 * hasn't loaded.
	 */
	const known = $derived.by(() => {
		if (selected) return blocks; // a mood feed is the chip's, and its shelves aren't home's
		const have = new Set(blocks.map((b) => b.key));
		const unloaded: Block[] = personal.home.seen
			.filter((t) => !have.has(t))
			.map((t) => ({ id: `seen:${t}`, key: t, title: t }));
		return unloaded.length ? arrangeSections([...blocks, ...unloaded], personal) : blocks;
	});

	// Every page of the feed adds to that memory. Only the unfiltered feed: a mood chip's shelves
	// belong to the chip, not to home's arrangement.
	$effect(() => {
		if (selected) return;
		const titles = feed.map((s) => s.title);
		if (titles.length) noteHomeSections(titles);
	});

	/** Latch the shelf whenever a page turns out to carry it. Called after every `home` change. */
	function noteForgotten() {
		const found = home?.sections.find(isForgotten);
		if (found) {
			forgotten = found;
			putCached(FORGOTTEN_KEY, found);
		}
		return !!found;
	}

	/** Forgotten favourites renders at the top but arrives deep in the feed. */
	const wantForgotten = () => !forgotten && !hidden.has(FORGOTTEN);

	/**
	 * A custom arrangement can only be honoured for the shelves that have loaded, so a section the
	 * user dragged upwards stayed missing until they scrolled to wherever YouTube actually put it.
	 * True while some section ranked *above* one already on screen hasn't arrived yet — the ones
	 * ranked below it land at the bottom regardless, which is what scrolling is for.
	 */
	function missingRanked() {
		const order = personal.home.order;
		if (!order.length) return false;
		const rank = new Map(order.map((k, i) => [k, i]));
		const here = new Set([RECENT, FAMILIAR, FORGOTTEN, ...feed.map((s) => s.title)]);
		let deepest = -1;
		for (const [k, r] of rank) if (here.has(k) && r > deepest) deepest = r;
		for (const [k, r] of rank) if (r < deepest && !here.has(k) && !hidden.has(k)) return true;
		return false;
	}

	/**
	 * Walk a few continuations up front rather than leaving those slots empty until the reader
	 * happens to scroll past them. Bounded — the feed is long and this is a nicety.
	 */
	async function seekForgotten(params: string | null) {
		if (params) return; // a mood feed is the chip's, and its shelves aren't home's
		seeking = true;
		try {
			for (let i = 0; i < 6; i++) {
				if (moreError || loadingMore) return;
				if (!wantForgotten() && !missingRanked()) return;
				if (selected !== params || !home?.continuation) return;
				await loadMore(); // latches the forgotten shelf itself if the page carries it
			}
		} finally {
			seeking = false;
		}
	}

	function showMore(section: { title: string; moreBrowseId?: string; moreParams?: string }) {
		const q = new URLSearchParams({ id: section.moreBrowseId!, title: section.title });
		if (section.moreParams) q.set('params', section.moreParams);
		goto(`/list?${q.toString()}`);
	}

	async function load(params: string | null = selected) {
		selected = params;
		const key = params ? `home:${params}` : 'home';
		const hit = getCached<HomePage>(key);
		forgotten = params ? null : getCached<HomeSection>(FORGOTTEN_KEY);
		if (hit) {
			home = hit;
			loading = false;
			noteForgotten();
			cater(hit, params);
		} else {
			loading = true;
		}
		error = null;
		try {
			const fresh = await api.getHome(params ?? undefined);
			// A stale response from a chip the user already clicked away from must not win.
			if (selected !== params) return;
			home = fresh;
			putCached(key, fresh);
			noteForgotten();
			cater(fresh, params);
			seekForgotten(params); // background: the feed is already on screen
		} catch (e) {
			if (!hit) error = String(e);
		} finally {
			loading = false;
		}
	}

	async function loadMore() {
		const token = home?.continuation;
		if (!token || loadingMore) return;
		loadingMore = true;
		moreError = false;
		const params = selected; // guard against chip switches mid-flight
		try {
			const more = await api.getHomeMore(token);
			if (selected !== params || home?.continuation !== token) return; // stale
			home = {
				...home!,
				sections: [...home!.sections, ...more.sections],
				// An empty page would leave the sentinel in view with nothing to show — treat it as the end.
				continuation: more.sections.length ? more.continuation : undefined
			};
			noteForgotten();
		} catch (e) {
			// Stop auto-loading and offer a retry — auto-retrying a visible sentinel would spin.
			moreError = true;
			toast.error('Could not load more');
		} finally {
			loadingMore = false;
		}
	}

	// Home doesn't scroll itself — <main> in the layout is the scroller, so the back-to-top button
	// has to watch the ancestor rather than the window.
	let scroller = $state<HTMLElement | null>(null);
	let scrolled = $state(false);
	function watchScroll(node: HTMLElement) {
		const el = node.closest('main');
		if (!el) return;
		scroller = el;
		const onScroll = () => (scrolled = el.scrollTop > 400);
		el.addEventListener('scroll', onScroll, { passive: true });
		return () => el.removeEventListener('scroll', onScroll);
	}

	let chipListEl: HTMLElement | null = null;
	let canScrollChipsLeft = $state(false);
	let canScrollChipsRight = $state(false);

	function updateChipsScrollState() {
		if (!chipListEl) return;
		canScrollChipsLeft = chipListEl.scrollLeft > 4;
		canScrollChipsRight = chipListEl.scrollLeft + chipListEl.clientWidth < chipListEl.scrollWidth - 4;
	}

	function scrollChips(delta: number) {
		if (!chipListEl) return;
		chipListEl.scrollBy({ left: delta, behavior: 'smooth' });
	}

	function trackChipScroll(node: HTMLElement) {
		chipListEl = node;
		updateChipsScrollState();
		const onScroll = () => updateChipsScrollState();
		const onResize = () => updateChipsScrollState();
		node.addEventListener('scroll', onScroll, { passive: true });
		window.addEventListener('resize', onResize);
		const ro = new ResizeObserver(() => updateChipsScrollState());
		ro.observe(node);

		return () => {
			node.removeEventListener('scroll', onScroll);
			window.removeEventListener('resize', onResize);
			ro.disconnect();
			if (chipListEl === node) chipListEl = null;
		};
	}

	// One page per approach to the bottom: the observer only fires when the sentinel *enters* view, so
	// an appended page that pushes it back out is required before the next fetch. rootMargin starts
	// the fetch early enough that the content is usually there by the time you scroll to it.
	function sentinel(node: HTMLElement) {
		const io = new IntersectionObserver(([e]) => e.isIntersecting && loadMore(), {
			rootMargin: '400px 0px'
		});
		io.observe(node);
		return () => io.disconnect();
	}

	/**
	 * YouTube's "From the community" shelf is already account-personalized, but it isn't tied to what
	 * the user actually plays *in Nocturne*. Swap its items for community playlists searched from
	 * their top artists, keeping the shelf's title and position. With no listening signal yet — or if
	 * the searches fail — YouTube's own items are left exactly as they came. Best-effort: this can
	 * never fail the page.
	 */
	async function cater(page: HomePage, params: string | null) {
		if (params) return; // a mood-filtered feed is the chip's, not the user's
		if (!page.sections.some((s) => /community/i.test(s.title))) return;
		const artists = topArtists(personal, 3);
		if (!artists.length) return;
		const key = `community:${artists.join('|')}`;
		let items = getCached<BrowseItem[]>(key);
		if (!items) {
			const lists = await Promise.all(
				artists.map((a) => api.searchCards(a, 'playlists').catch(() => [] as BrowseItem[]))
			);
			items = interleave(lists, 20);
			if (!items.length) return;
			putCached(key, items);
		}
		if (selected !== params) return; // the user clicked away to a mood feed
		// Re-locate the shelf instead of patching the page we were handed: `home` has very likely moved
		// on while the searches ran (a revalidation, or the Forgotten favourites crawl appending pages).
		const idx = home?.sections.findIndex((s) => /community/i.test(s.title)) ?? -1;
		if (idx < 0) return;
		home = { ...home!, sections: home!.sections.map((s, i) => (i === idx ? { ...s, items } : s)) };
	}

	// Chips only refresh when a response actually carries them (never blank the row mid-switch).
	$effect(() => {
		if (home?.chips?.length) chips = home.chips.filter((c) => c.title !== 'Podcasts');
	});

	onMount(() => load(null));

	// On Repeat crosses its threshold while you listen, so re-check on every track change rather
	// than once per visit: sitting on home through your fifth song should be enough to see the tile.
	// The check is a local SQLite read, and `seedPick` is what actually decides.
	$effect(() => {
		playback.now?.videoId;
		seedOnRepeatPick();
	});
</script>

<div {@attach watchScroll}>
	<HomeHero />
	{#if chips.length || personal.home.chips}
		<div class="sticky top-3.5 z-20 my-2 px-6 flex w-fit max-w-full items-center gap-2">
			<!-- Customize pill next to the vibe tab bar -->
			<button
				type="button"
				onclick={() => (editing = true)}
				title="Customize home"
				aria-label="Customize home"
				class="flex h-9 shrink-0 cursor-pointer items-center gap-1.5 rounded-[calc(var(--radius,0.33rem)+4px)] border border-border/70 bg-muted/80 px-3 text-xs font-medium text-foreground shadow-md backdrop-blur-md transition-all hover:bg-muted hover:border-border hover:shadow-lg active:scale-95"
			>
				<HugeiconsIcon icon={DashboardSquareEditIcon} class="h-4 w-4 text-primary" />
				<span class="hidden sm:inline">Customize</span>
			</button>

			{#if personal.home.chips && chips.length}
				<div class="flex items-center gap-1 rounded-[calc(var(--radius,0.33rem)+4px)] border border-border/60 bg-muted/80 p-1 shadow-md backdrop-blur-md max-w-full">
					{#if canScrollChipsLeft}
						<button
							type="button"
							onclick={() => scrollChips(-200)}
							aria-label="Scroll filters left"
							class="flex h-8 w-7 shrink-0 items-center justify-center rounded-[var(--radius,0.33rem)] text-muted-foreground transition-colors hover:bg-foreground/10 hover:text-foreground cursor-pointer"
						>
							<HugeiconsIcon icon={ArrowLeft01Icon} class="h-3.5 w-3.5" />
						</button>
					{/if}

					<div
						{@attach trackChipScroll}
						class="no-scrollbar flex max-w-full items-center gap-1 overflow-x-auto overflow-y-hidden select-none"
					>
						<!-- An explicit "All" is the way out of a filter. -->
						<button
							onclick={() => load(null)}
							class="gap-1.5 rounded-[var(--radius,0.33rem)] border border-transparent px-3.5 py-1.5 text-sm font-medium transition-all cursor-pointer whitespace-nowrap {!selected
								? 'bg-foreground/15 text-foreground shadow-xs border-foreground/10 dark:bg-white/15 dark:border-white/10 dark:text-foreground'
								: 'text-foreground/60 hover:text-foreground dark:text-muted-foreground dark:hover:text-foreground'}"
						>
							All
						</button>
						{#each chips as chip (chip.params)}
							<button
								onclick={() => load(selected === chip.params ? null : chip.params)}
								class="gap-1.5 rounded-[var(--radius,0.33rem)] border border-transparent px-3.5 py-1.5 text-sm font-medium transition-all cursor-pointer whitespace-nowrap {selected === chip.params
									? 'bg-foreground/15 text-foreground shadow-xs border-foreground/10 dark:bg-white/15 dark:border-white/10 dark:text-foreground'
									: 'text-foreground/60 hover:text-foreground dark:text-muted-foreground dark:hover:text-foreground'}"
							>
								{chip.title}
							</button>
						{/each}
					</div>

					{#if canScrollChipsRight}
						<button
							type="button"
							onclick={() => scrollChips(200)}
							aria-label="Scroll filters right"
							class="flex h-8 w-7 shrink-0 items-center justify-center rounded-[var(--radius,0.33rem)] text-muted-foreground transition-colors hover:bg-foreground/10 hover:text-foreground cursor-pointer"
						>
							<HugeiconsIcon icon={ArrowRight01Icon} class="h-3.5 w-3.5" />
						</button>
					{/if}
				</div>
			{/if}
		</div>
	{:else if loading && personal.home.chips}
		<!-- Hold the bar's height on a cold load -->
		<div class="sticky top-3.5 z-20 my-2 px-6 flex w-fit max-w-full items-center gap-2" aria-hidden="true">
			<button
				type="button"
				onclick={() => (editing = true)}
				class="flex h-9 shrink-0 cursor-pointer items-center gap-1.5 rounded-[calc(var(--radius,0.33rem)+4px)] border border-border/70 bg-muted/80 px-3 text-xs font-medium text-foreground shadow-md backdrop-blur-md"
			>
				<HugeiconsIcon icon={DashboardSquareEditIcon} class="h-4 w-4 text-primary" />
				<span class="hidden sm:inline">Customize</span>
			</button>
			<div class="no-scrollbar flex items-center gap-1 overflow-hidden rounded-[calc(var(--radius,0.33rem)+4px)] border border-border/60 bg-muted/80 p-1 shadow-md backdrop-blur-md">
				{#each ['w-12', 'w-20', 'w-24', 'w-16', 'w-28', 'w-20'] as w, i (i)}
					<Skeleton class="h-8 shrink-0 rounded-[var(--radius,0.33rem)] {w}" />
				{/each}
			</div>
		</div>
	{/if}
	<div class="px-6 pb-6 pt-2">
		{#snippet shelfSkeletons(n: number)}
			{#each Array(n) as _, s (s)}
				<section aria-hidden="true">
					<Skeleton class="mb-3 h-5 w-40 rounded" />
					<div class="flex gap-2 overflow-hidden pb-2">
						{#each Array(6) as _, i (i)}
							<div class="w-40 shrink-0"><MediaCardSkeleton /></div>
						{/each}
					</div>
				</section>
			{/each}
		{/snippet}
		<!-- One ordered column, so the two sections the app builds itself sit among YouTube's shelves
		     instead of above them, and a drag in the Edit modal can put any of them anywhere.
		     gap-10, not gap-8: with a heading, a row of cards and no rule between them, shelves any
		     closer than this stop reading as separate sections. -->
		<div class="content-in flex flex-col gap-10">
			<a
				href="/rewind"
				class="group flex items-center justify-between gap-4 rounded-2xl border border-white/12 bg-gradient-to-r from-violet-500/15 via-fuchsia-500/10 to-rose-500/15 px-5 py-3.5 backdrop-blur-md transition-all hover:border-white/25 hover:from-violet-500/20 hover:to-rose-500/20"
			>
				<div>
					<div class="text-[10.5px] font-bold uppercase tracking-[0.14em] text-violet-300">
						Nocturne Rewind · {new Date().getFullYear()}
					</div>
					<div class="mt-0.5 text-sm font-semibold text-foreground">
						Your year in sound is ready
					</div>
				</div>
				<span class="inline-flex shrink-0 items-center gap-1 rounded-full bg-white px-3.5 py-1.5 text-xs font-semibold text-black transition-transform group-hover:translate-x-0.5">
					<span>Explore</span>
					<HugeiconsIcon icon={ArrowRight01Icon} class="h-3.5 w-3.5" />
				</span>
			</a>
			{#if visible.length === 0 && !loading}
				<div class="flex flex-col items-center justify-center py-20 text-center">
					<p class="text-sm font-medium text-muted-foreground">Everything on home is switched off.</p>
					<Button variant="outline" size="sm" class="mt-3 cursor-pointer" onclick={() => (editing = true)}>
						Customize home
					</Button>
				</div>
			{/if}
			{#each visible as block (block.id)}
				{#if block.key === SHORTCUTS}
					<Shortcuts onEdit={() => (editing = true)} />
				{:else if block.shelf}
					<Shelf
						title={block.shelf.title}
						items={block.shelf.items}
						size={personal.home.cards}
						queueAll={false}
						community={/community/i.test(block.shelf.title)}
						onMore={block.shelf.moreBrowseId ? () => showMore(block.shelf!) : undefined}
					/>
				{:else if block.key === RECENT}
					{#if recent.length}<RecentRail items={recent} />{/if}
				{:else if block.key === FAMILIAR}
					<FamiliarArtists />
				{:else if forgotten}
					<ForgottenFavourites
						section={forgotten}
						onMore={forgotten.moreBrowseId ? () => showMore(forgotten!) : undefined}
					/>
				{:else if seeking}
					<!-- Hold the slot open while the crawl runs, so landing the shelf doesn't shove the feed
					     down under the reader's cursor. -->
					<div aria-hidden="true">
						<Skeleton class="mb-3 h-5 w-48 rounded" />
						<div class="columns-1 gap-x-6 md:columns-2 xl:columns-3">
							{#each Array(15) as _, i (i)}
								<div class="break-inside-avoid"><TrackRowSkeleton /></div>
							{/each}
						</div>
					</div>
				{/if}
			{/each}
			{#if loading}
				{@render shelfSkeletons(3)}
			{:else if error}
				<ErrorState message={error} onRetry={() => load(selected)} />
			{:else if !home?.sections.length}
				<!-- A dead end needs a way out, not a sentence. Signed out, that's the sign-in that fills
				     this page; signed in, an empty feed is a bad response and retrying usually fixes it. -->
				<div class="flex flex-col items-center gap-3 py-20 text-center">
					<HugeiconsIcon icon={MusicNote01Icon} class="h-8 w-8 text-muted-foreground/40" />
					<p class="max-w-sm text-sm text-muted-foreground">
						{auth.account?.signedIn
							? 'Your home feed came back empty this time.'
							: 'Sign in and home fills up with mixes and playlists built from what you listen to.'}
					</p>
					{#if auth.account?.signedIn}
						<Button variant="outline" size="sm" onclick={() => load(selected)}>Try again</Button>
					{:else}
						<Button size="sm" onclick={() => api.loginWebview()}>Sign in with Google</Button>
					{/if}
				</div>
			{:else if home.continuation}
				{#if moreError}
					<div class="p-3 text-center">
						<Button variant="outline" size="sm" onclick={loadMore} disabled={loadingMore}>
							{loadingMore ? 'Loading…' : 'Try again'}
						</Button>
					</div>
				{:else}
					<!-- Skeletons only while a page is actually in flight; the sentinel above them is what
					     triggers the fetch when it scrolls into range. -->
					<div class="flex flex-col gap-10" aria-busy={loadingMore}>
						<div {@attach sentinel}></div>
						{#if loadingMore}{@render shelfSkeletons(2)}{/if}
					</div>
				{/if}
			{/if}
		</div>
	</div>
</div>

{#if scrolled}
	<!-- Centered floating pill: never covered by sidebars, clears the player bar -->
	<div
		transition:fade={{ duration: 150 }}
		class="pointer-events-none fixed inset-x-0 z-20 flex justify-center {playback.now
			? 'bottom-24'
			: 'bottom-6'}"
	>
		<button
			onclick={() => scroller?.scrollTo({ top: 0, behavior: 'smooth' })}
			aria-label="Back to top"
			class="pointer-events-auto flex items-center gap-1.5 rounded-full border border-border/70 bg-card/90 px-3.5 py-1.5 text-xs font-semibold text-foreground shadow-lg backdrop-blur-md transition-all hover:scale-105 hover:bg-card cursor-pointer"
		>
			<HugeiconsIcon icon={ArrowUpBigIcon} class="h-3.5 w-3.5 text-primary" />
			<span>Back to top</span>
		</button>
	</div>
{/if}

<HomeLayoutDialog bind:open={editing} sections={known} />
