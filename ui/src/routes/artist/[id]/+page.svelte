<script lang="ts">
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import { HugeiconsIcon } from '@hugeicons/svelte';
	import {
		ShuffleIcon,
		Radio02Icon,
		Add01Icon,
		Tick02Icon,
		MoreVerticalIcon,
		DashboardSquare02Icon,
		Share08Icon,
		BookmarkAdd02Icon,
		BookmarkCheck02Icon,
		ArrowRight01Icon,
		ArrowUp01Icon,
		ArrowDown01Icon,
		Cancel01Icon
	} from '@hugeicons/core-free-icons';
	import Hls from 'hls.js';
	import { appearance } from '$lib/theme.svelte';
	import MediaCardSkeleton from '$lib/components/MediaCardSkeleton.svelte';
	import TrackRow from '$lib/components/TrackRow.svelte';
	import TrackRowSkeleton from '$lib/components/TrackRowSkeleton.svelte';
	import ErrorState from '$lib/components/ErrorState.svelte';
	import Shelf from '$lib/components/Shelf.svelte';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import * as api from '$lib/api';
	import type { ArtistPage, BrowseItem, PlaylistPage } from '$lib/api';
	import {
		addPick,
		openShare,
		auth,
		isSaved,
		playback,
		openAddToPlaylist,
		playFrom,
		startRadio,
		toast,
		toggleSaved,
		blockArtist,
		unblockArtist,
		isArtistBlocked
	} from '$lib/player.svelte';
	import { getCached, putCached } from '$lib/pagecache';
	import { aiOverrideOf, classifyArtist, setAiOverride } from '$lib/aifilter.svelte';
	import { anchorMenu, fitMenu, NO_ANCHOR } from '$lib/menu';

	let artist = $state<ArtistPage | null>(null);
	let appleArt = $state<api.AppleArtistArt | null>(null);
	let logoFailed = $state(false);
	let videoEl = $state<HTMLVideoElement | null>(null);
	let videoReady = $state(false);
	let bannerExpanded = $state(false);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let expanded = $state(false);
	let subscribed = $state(false);
	let subBusy = $state(false);
	let shuffleBusy = $state(false);

	const id = $derived(page.params.id ?? '');
	const nowId = $derived(playback.now?.videoId);
	// Saved to the library on this machine (the signed-out counterpart of subscribing).
	const savedHere = $derived(isSaved(id));
	const heroImage = $derived(appleArt?.heroUrl || artist?.thumbnail || null);
	const artistVideoUrl = $derived(!appearance.reduceMotion ? (appleArt?.videoUrl ?? null) : null);

	function fetchArtistVisuals(cid: string, a: ArtistPage) {
		if (!a.name) return;
		const titles: string[] = [];
		for (const s of a.topSongs.slice(0, 12)) {
			if (s.title) titles.push(s.title);
		}
		for (const sec of a.sections) {
			for (const item of sec.items.slice(0, 8)) {
				if (item.title) titles.push(item.title);
			}
		}
		void api
			.getAppleArtistArt(a.name, titles)
			.then((res) => {
				if (cid !== id) return;
				appleArt = res;
				logoFailed = false;
			})
			.catch(() => {});
	}

	async function load(cid: string) {
		const key = `artist:${cid}`;
		const hit = getCached<ArtistPage>(key);
		appleArt = null;
		logoFailed = false;
		videoReady = false;
		bannerExpanded = false;
		if (hit) {
			artist = hit;
			subscribed = hit.subscribed;
			loading = false;
			fetchArtistVisuals(cid, hit);
		} else {
			loading = true;
			artist = null;
		}
		error = null;
		expanded = false;
		try {
			const fresh = await api.getArtist(cid);
			if (cid !== id) return; // superseded by navigation — drop the stale response
			artist = fresh;
			subscribed = fresh.subscribed;
			putCached(key, fresh);
			fetchArtistVisuals(cid, fresh);
		} catch (e) {
			if (cid !== id) return;
			if (!hit) error = String(e);
		} finally {
			if (cid === id) loading = false;
		}
	}

	// Attach Apple Music HLS / MP4 looping video to the hero <video> element.
	$effect(() => {
		const el = videoEl;
		const url = artistVideoUrl;
		videoReady = false;
		if (!el || !url) return;

		let hls: Hls | null = null;
		const onPlaying = () => (videoReady = true);
		const onVis = () => {
			if (document.hidden) el.pause();
			else void el.play().catch(() => {});
		};
		el.addEventListener('playing', onPlaying);
		document.addEventListener('visibilitychange', onVis);

		if (url.includes('.m3u8') && Hls.isSupported()) {
			hls = new Hls({
				enableWorker: false,
				lowLatencyMode: false,
				maxBufferLength: 10
			});
			hls.loadSource(url);
			hls.attachMedia(el);
			hls.on(Hls.Events.MANIFEST_PARSED, () => {
				if (!document.hidden) void el.play().catch(() => {});
			});
		} else {
			el.src = url;
			if (!document.hidden) void el.play().catch(() => {});
		}

		return () => {
			el.removeEventListener('playing', onPlaying);
			document.removeEventListener('visibilitychange', onVis);
			if (hls) {
				hls.destroy();
			} else {
				el.removeAttribute('src');
				el.load();
			}
		};
	});

	// Scrolling up past the top expands the hero banner to showcase artwork/video; scrolling down collapses it.
	function onHeroWheel(e: WheelEvent) {
		const scroller = (e.currentTarget as HTMLElement | null)?.closest('main');
		const atTop = !scroller || scroller.scrollTop <= 4;
		if (e.deltaY < -18 && atTop && !bannerExpanded) {
			bannerExpanded = true;
		} else if (e.deltaY > 18 && bannerExpanded) {
			bannerExpanded = false;
		}
	}

	$effect(() => {
		if (id) load(id);
	});

	// ⋯ options menu, positioned `fixed` at the button so it isn't clipped (matches the album page).
	let menuOpen = $state(false);
	let anchor = $state(NO_ANCHOR);

	function openMenu(e: MouseEvent) {
		anchor = anchorMenu(e);
		menuOpen = true;
	}

	// This artist as a card, for the sidebar's last-played sort and the Shortcuts grid.
	const asItem = (): BrowseItem => ({
		kind: 'artist',
		id,
		title: artist?.name ?? 'Artist',
		subtitle: artist?.subscribers,
		thumbnail: artist?.thumbnail
	});

	// Shuffles the whole top-songs playlist (what "See all" opens), not just the 5 rows on this
	// page. The backend walks the continuation in the background, so playback starts immediately
	// on the first ~100. Artists without that playlist fall back to the visible rows.
	async function shuffle() {
		if (!artist || shuffleBusy) return;
		const pid = artist.topSongsId;
		if (pid) {
			const cid = id;
			shuffleBusy = true;
			try {
				const key = `playlist:${pid}`;
				const pl = getCached<PlaylistPage>(key) ?? (await api.getPlaylist(pid));
				if (cid !== id) return; // navigated away mid-fetch
				putCached(key, pl);
				if (pl.items.length) {
					playFrom(asItem(), pl.items, null, pid, true, pl.continuation);
					return;
				}
			} catch (e) {
				toast.error(String(e));
				return;
			} finally {
				shuffleBusy = false;
			}
		}
		if (artist.topSongs.length) playFrom(asItem(), artist.topSongs, null, undefined, true);
	}

	async function toggleSub() {
		if (!artist || subBusy) return;
		const next = !subscribed;
		subBusy = true;
		subscribed = next; // optimistic
		try {
			await api.subscribe(artist.channelId, next);
			putCached(`artist:${id}`, { ...artist, subscribed: next }); // keep the cache truthful
			toast.success(next ? `Subscribed to ${artist.name ?? ''}` : `Unsubscribed`);
		} catch (e) {
			subscribed = !next; // revert
			toast.error(String(e));
		} finally {
			subBusy = false;
		}
	}

	function showMore(section: { title: string; moreBrowseId?: string; moreParams?: string }) {
		const q = new URLSearchParams({ id: section.moreBrowseId!, title: section.title });
		if (section.moreParams) q.set('params', section.moreParams);
		goto(`/list?${q.toString()}`);
	}
</script>

{#if loading}
	<div class="relative flex min-h-[45vh] flex-col justify-end overflow-hidden border-b">
		<Skeleton class="absolute inset-0 h-full w-full rounded-none" />
		<div class="relative space-y-4 p-8">
			<Skeleton class="h-12 w-1/2 rounded-lg" />
			<Skeleton class="h-4 w-40 rounded" />
			<div class="flex gap-3">
				<Skeleton class="h-11 w-28 rounded-full" />
				<Skeleton class="h-11 w-32 rounded-full" />
			</div>
		</div>
	</div>
	<div class="flex flex-col gap-8 p-6">
		<section>
			<Skeleton class="mb-3 h-6 w-32 rounded" />
			{#each Array(5) as _, i (i)}
				<TrackRowSkeleton />
			{/each}
		</section>
		<section>
			<Skeleton class="mb-3 h-6 w-40 rounded" />
			<div class="flex gap-2 overflow-hidden pb-2">
				{#each Array(6) as _, i (i)}
					<div class="w-40 shrink-0"><MediaCardSkeleton /></div>
				{/each}
			</div>
		</section>
	</div>
{:else if error}
	<div class="p-6"><ErrorState message={error} onRetry={() => load(id)} /></div>
{:else if artist}
	<!-- Hero -->
	<div
		onwheel={onHeroWheel}
		class="content-in relative flex flex-col justify-end overflow-hidden transition-[min-height] duration-500 ease-[cubic-bezier(0.22,1,0.36,1)] {bannerExpanded
			? 'min-h-[78vh]'
			: 'min-h-[52vh]'}"
		style={appleArt?.background ? `background-color: ${appleArt.background};` : undefined}
	>
		{#if heroImage}
			<img
				src={heroImage}
				alt=""
				class="absolute inset-0 h-full w-full object-cover object-top transition-transform duration-700 ease-out {bannerExpanded
					? 'scale-100'
					: 'scale-[1.03]'}"
			/>
		{/if}
		{#if artistVideoUrl}
			<video
				bind:this={videoEl}
				muted
				loop
				playsinline
				autoplay
				class="pointer-events-none absolute inset-0 h-full w-full object-cover object-center transition-opacity duration-700 {videoReady
					? 'opacity-100'
					: 'opacity-0'}"
			></video>
		{/if}
		<div
			class="pointer-events-none absolute inset-0 transition-opacity duration-500 {bannerExpanded
				? 'bg-gradient-to-t from-background via-background/25 to-transparent'
				: 'bg-gradient-to-t from-background via-background/55 to-background/10'}"
		></div>

		<!-- Expand / collapse banner button -->
		{#if heroImage || artistVideoUrl}
			<button
				type="button"
				onclick={() => (bannerExpanded = !bannerExpanded)}
				class="absolute top-4 right-5 z-10 inline-flex cursor-pointer items-center gap-1.5 rounded-full border border-white/15 bg-black/35 px-3 py-1.5 text-xs font-medium text-white/90 backdrop-blur-md transition hover:bg-black/55"
				title={bannerExpanded ? 'Collapse artist banner' : 'Expand artist banner (or scroll up at top)'}
			>
				<HugeiconsIcon
					icon={ArrowDown01Icon}
					altIcon={ArrowUp01Icon}
					showAlt={bannerExpanded}
					class="h-3.5 w-3.5"
				/>
				<span>{bannerExpanded ? 'Collapse banner' : 'View banner'}</span>
			</button>
		{/if}

		<div class="relative max-w-3xl p-8">
			{#if appleArt?.logoUrl && !logoFailed}
				<h1 class="sr-only">{artist.name}</h1>
				<img
					src={appleArt.logoUrl}
					alt={artist.name}
					onerror={() => (logoFailed = true)}
					class="max-h-24 max-w-[min(460px,82%)] object-contain object-left drop-shadow-[0_4px_20px_rgba(0,0,0,0.6)] sm:max-h-28"
				/>
			{:else}
				<h1 class="font-heading text-5xl font-bold tracking-tight drop-shadow-lg">{artist.name}</h1>
			{/if}
			{#if artist.subscribers || artist.monthlyListeners}
				<p class="mt-2 text-sm text-muted-foreground">
					{#if artist.subscribers}{artist.subscribers}{/if}
					{#if artist.subscribers && artist.monthlyListeners}<br />{/if}
					{#if artist.monthlyListeners}{artist.monthlyListeners}{/if}
				</p>
			{/if}
			{#if artist.description}
				<p class="mt-3 max-w-2xl text-sm text-foreground/80 {expanded ? '' : 'line-clamp-2'}">
					{artist.description}
				</p>
				<button
					class="mt-1 text-xs font-semibold uppercase text-muted-foreground hover:text-foreground"
					onclick={() => (expanded = !expanded)}
				>
					{expanded ? 'Less' : 'More'}
				</button>
			{/if}
			<div class="mt-5 flex items-center gap-3">
				<button
					class="flex items-center gap-2 rounded-full bg-foreground px-5 py-2.5 text-sm font-semibold text-background transition hover:opacity-90 disabled:opacity-50"
					onclick={shuffle}
					disabled={!artist.topSongs.length || shuffleBusy}
				>
					<HugeiconsIcon icon={ShuffleIcon} class="h-4 w-4" /> Shuffle
				</button>
				<!-- The deep counterpart to Shuffle above: that one is the finite top-songs playlist,
				     this one asks YouTube for the artist's own endless mix. -->
				<button
					class="flex cursor-pointer items-center gap-2 rounded-full border px-5 py-2.5 text-sm font-semibold transition hover:bg-accent/10"
					onclick={() => startRadio('artist', id, artist?.name)}
				>
					<HugeiconsIcon icon={Radio02Icon} class="h-4 w-4" /> Radio
				</button>
				{#if artist?.name}
					{@const artistName = artist.name}
					{@const verdict = classifyArtist(id, artistName)}
					{@const override = aiOverrideOf(id, artistName)}
					<button
						type="button"
						class="flex cursor-pointer items-center gap-1.5 rounded-full border px-4 py-2.5 text-xs font-semibold transition hover:bg-accent/10 {verdict !== 'clean'
							? 'border-amber-500/40 bg-amber-500/15 text-amber-400'
							: 'text-muted-foreground'}"
						onclick={() => {
							const next = override === 'ai' ? 'human' : override === 'human' ? 'reset' : verdict !== 'clean' ? 'human' : 'ai';
							setAiOverride(id, artistName, next);
							toast.info(next === 'ai' ? 'Marked as AI-generated' : next === 'human' ? 'Marked as not AI' : 'Reset AI tag to community list');
						}}
						title="Click to override AI-generated music tag"
					>
						<span>{verdict !== 'clean' ? 'AI Artist' : override === 'human' ? 'Not AI' : 'Mark AI'}</span>
					</button>
				{/if}
				<!-- Subscribing is a YouTube write action. Signed out, the same slot saves the artist to
				     the local library instead of offering a button that can only fail. -->
				{#if auth.account?.signedIn}
					<button
						class="flex items-center gap-2 rounded-full border px-5 py-2.5 text-sm font-semibold transition hover:bg-accent/10 disabled:opacity-60 {subscribed
							? 'border-primary text-primary'
							: ''}"
						onclick={toggleSub}
						disabled={subBusy}
					>
						<HugeiconsIcon icon={Add01Icon} altIcon={Tick02Icon} showAlt={subscribed} class="h-4 w-4" />
						{subscribed ? 'Subscribed' : 'Subscribe'}
					</button>
				{:else}
					<button
						class="flex cursor-pointer items-center gap-2 rounded-full border px-5 py-2.5 text-sm font-semibold transition hover:bg-accent/10 {savedHere
							? 'border-primary text-primary'
							: ''}"
						onclick={() =>
							toast.success(
								toggleSaved(asItem()) ? 'Saved to library' : 'Removed from library'
							)}
					>
						<HugeiconsIcon
							icon={BookmarkAdd02Icon}
							altIcon={BookmarkCheck02Icon}
							showAlt={savedHere}
							class="h-4 w-4"
						/>
						{savedHere ? 'In library' : 'Save to library'}
					</button>
				{/if}
				{#if isArtistBlocked(id, artist?.name)}
					<button
						class="flex cursor-pointer items-center gap-2 rounded-full border border-destructive/60 bg-destructive/10 px-4 py-2.5 text-sm font-semibold text-destructive transition hover:bg-destructive/20"
						onclick={() => unblockArtist(id || (artist?.name ?? ''))}
						title="Unblock artist"
					>
						<HugeiconsIcon icon={Cancel01Icon} class="h-4 w-4" />
						Blocked
					</button>
				{:else}
					<button
						class="flex cursor-pointer items-center gap-2 rounded-full border border-border px-4 py-2.5 text-sm font-semibold text-muted-foreground transition hover:border-destructive/60 hover:text-destructive hover:bg-destructive/10"
						onclick={() => blockArtist(artist?.name ?? '', id)}
						title="Block this artist from playing"
					>
						<HugeiconsIcon icon={Cancel01Icon} class="h-4 w-4" />
						Block
					</button>
				{/if}
				<button
					class="flex h-10 w-10 cursor-pointer items-center justify-center rounded-full border text-muted-foreground transition hover:bg-accent/10 hover:text-foreground"
					onclick={openMenu}
					aria-label="More options"
				>
					<HugeiconsIcon icon={MoreVerticalIcon} class="h-5 w-5" />
				</button>
			</div>
		</div>
	</div>

	<div class="content-in flex flex-col gap-8 p-6">
		{#if artist.topSongs.length}
			<section>
				<!-- Same header shape as Shelf: title and "See all" both navigate. -->
				<div class="mb-3 flex items-baseline justify-between gap-3">
					{#if artist.topSongsId}
						<button
							class="min-w-0 cursor-pointer text-left hover:underline"
							onclick={() => goto(`/playlist/${artist!.topSongsId}`)}
							title="See all top songs"
						>
							<h2 class="truncate font-heading text-xl font-bold">Top songs</h2>
						</button>
						<button
							class="flex shrink-0 cursor-pointer items-center gap-0.5 text-xs font-medium text-muted-foreground transition-colors hover:text-foreground"
							onclick={() => goto(`/playlist/${artist!.topSongsId}`)}
						>
							See all
							<HugeiconsIcon icon={ArrowRight01Icon} class="h-3.5 w-3.5" />
						</button>
					{:else}
						<h2 class="truncate font-heading text-xl font-bold">Top songs</h2>
					{/if}
				</div>
				{#each artist.topSongs as song, i (song.video_id + i)}
					<TrackRow
						{song}
						showPlayCount
						active={song.video_id === nowId}
						onplay={() => playFrom(asItem(), artist!.topSongs, i)}
						onAdd={() => openAddToPlaylist(song)}
					/>
				{/each}
			</section>
		{/if}

		{#each artist.sections as section, i (i + ':' + section.title)}
			<Shelf
				title={section.title}
				items={section.items}
				headingClass="font-heading text-xl font-bold"
				onMore={section.moreBrowseId ? () => showMore(section) : undefined}
			/>
		{/each}
	</div>
{/if}

{#if menuOpen}
	<button
		class="fixed inset-0 z-40 cursor-default"
		onclick={() => (menuOpen = false)}
		oncontextmenu={(e) => {
			e.preventDefault();
			menuOpen = false;
		}}
		aria-label="Close menu"
	></button>
	<div
		class="fixed z-50 min-w-52 animate-in rounded-lg border border-border/80 bg-popover/85 p-1 text-popover-foreground shadow-2xl backdrop-blur-2xl duration-150 fade-in-0 zoom-in-95"
		style={anchor.style}
		{@attach fitMenu(anchor)}
	>
		<button
			class="flex w-full cursor-pointer items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent/10"
			onclick={() => {
				menuOpen = false;
				addPick(asItem());
			}}
		>
			<HugeiconsIcon icon={DashboardSquare02Icon} class="h-4 w-4" /> Add to shortcuts
		</button>
		<button
			class="flex w-full cursor-pointer items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent/10"
			onclick={() => {
				menuOpen = false;
				openShare(asItem());
			}}
		>
			<HugeiconsIcon icon={Share08Icon} class="h-4 w-4" /> Share
		</button>
		{#if isArtistBlocked(id, artist?.name)}
			<button
				class="flex w-full cursor-pointer items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm text-destructive hover:bg-destructive/10"
				onclick={() => {
					menuOpen = false;
					unblockArtist(id || (artist?.name ?? ''));
				}}
			>
				<HugeiconsIcon icon={Cancel01Icon} class="h-4 w-4" /> Unblock artist
			</button>
		{:else}
			<button
				class="flex w-full cursor-pointer items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm text-destructive hover:bg-destructive/10"
				onclick={() => {
					menuOpen = false;
					blockArtist(artist?.name ?? '', id);
				}}
			>
				<HugeiconsIcon icon={Cancel01Icon} class="h-4 w-4" /> Block artist
			</button>
		{/if}
	</div>
{/if}
