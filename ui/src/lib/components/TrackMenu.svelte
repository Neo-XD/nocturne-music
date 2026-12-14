<script lang="ts">
	// The ⋯ options menu shared by TrackRow (inline trigger) and MediaCard (overlay trigger).
	// Right-clicking anywhere in the surrounding `[data-ctx]` element opens the same menu at the
	// pointer (see `ctxHost`), which is what a track row's whole surface is for.
	// The queue actions + like are universal; go-to-artist/album/playlist show when the song carries
	// them. The popup is `fixed`, anchored at the trigger and moved to <body> (`toBody`), so no
	// scroll container clips it and no contained ancestor becomes its containing block.
	import { goto } from '$app/navigation';
	import { HugeiconsIcon } from '@hugeicons/svelte';
	import {
		MoreHorizontalIcon,
		MoreVerticalIcon,
		PlayListAddIcon,
		PlayListRemoveIcon,
		ArrowUpNarrowWideIcon,
		ArrowDownWideNarrowIcon,
		Radio02Icon,
		ThumbsUpIcon,
		ThumbsDownIcon,
		UserListIcon,
		Vynil02Icon,
		DashboardSquare02Icon,
		Share08Icon,
		PreferenceVerticalIcon,
		BookmarkAdd02Icon,
		BookmarkMinus02Icon,
		Cancel01Icon,
		Download01Icon,
		SparklesIcon,
		ArrowTurnBackwardIcon
	} from '@hugeicons/core-free-icons';
	import * as api from '$lib/api';
	import type { SongItem } from '$lib/api';
	import { anchorMenu, ctxHost, fitMenu, NO_ANCHOR, toBody } from '$lib/menu';
	import {
		addPick,
		blockArtist,
		enqueue,
		isItemSavedInLibrary,
		openShare,
		personal,
		ratingOf,
		removePick,
		startRadio,
		toggleItemLibrary,
		toggleRating,
		toast,
		isSongDownloaded,
		deleteDownloadedSong,
		openDownloadSongPicker,
		openUpgradeQuality,
		playback
	} from '$lib/player.svelte';
	import { openLyricSelector } from '$lib/lyric-selector.svelte';
	import TempoPitchDialog from './TempoPitchDialog.svelte';

	let {
		song,
		triggerClass = '',
		onAdd,
		onRemove,
		onAction,
		removeLabel = 'Remove from playlist',
		linksOnly = false
	}: {
		song: SongItem;
		/** Classes for the ⋯ trigger button (positioning differs per host: inline vs overlay). */
		triggerClass?: string;
		/** Adds an "Add to playlist" menu item. */
		onAdd?: () => void;
		/** Adds a remove menu item (label via `removeLabel`). */
		onRemove?: () => void;
		/** Fired after any menu action runs (lets search popups dismiss after the action). */
		onAction?: () => void;
		removeLabel?: string;
		/** Player-bar variant: ⋮ trigger, and only artist/album/shortcuts (queue and like already
		    have their own buttons there). */
		linksOnly?: boolean;
	} = $props();

	// Already on the home grid: the menu offers the way out rather than a second copy.
	const isPick = $derived(personal.picks.some((p) => p.id === song.video_id));

	let menuOpen = $state(false);
	// Player-bar only: tempo/pitch belong to playback, not to a row you happen to be pointing at.
	let advancedOpen = $state(false);
	let anchor = $state(NO_ANCHOR);

	/** "3:21" / "1:02:03" → seconds. */
	function durationSecs(duration?: string): number | undefined {
		if (!duration) return undefined;
		const parts = duration.split(':');
		if (
			(parts.length !== 2 && parts.length !== 3) ||
			parts.some((part) => !/^\d+$/.test(part))
		) {
			return undefined;
		}
		const values = parts.map(Number);
		if (values.slice(1).some((part) => part >= 60)) return undefined;
		return values.reduce((total, part) => total * 60 + part, 0);
	}

	function startDownload() {
		openDownloadSongPicker(song);
	}

	// Click on the ⋯ opens under the button; right-click on the host row opens at the pointer.
	function openMenu(e: MouseEvent) {
		e.preventDefault(); // a right-click must not also raise WebKit's own menu
		e.stopPropagation();
		anchor = anchorMenu(e, { align: 'right' });
		menuOpen = true;
	}
	// stopPropagation everywhere: the trigger sits inside a clickable row (TrackRow's whole row is a
	// play target), so its click must not reach the row's onplay (e.g. replacing the queue with the
	// playlist). The popup itself now lives at <body> and no longer bubbles into the row, but these
	// stay: they cost nothing and the trigger still needs them.
	function run(e: MouseEvent, action?: () => void) {
		e.stopPropagation();
		menuOpen = false;
		action?.();
		onAction?.();
	}
	// Right-clicking off the menu dismisses it, same as a left click: the backdrop swallows the
	// event, so the row underneath never sees it.
	function close(e: MouseEvent) {
		e.preventDefault();
		e.stopPropagation();
		menuOpen = false;
	}

	const rated = $derived(ratingOf(song));
	const inLibrary = $derived(isItemSavedInLibrary(song));
	// A local file has no YouTube identity: liking it or putting it in a YTM playlist is not a
	// thing, so those items don't show. Queue, shortcuts and go-to-album work normally.
	const isLocal = $derived(api.isLocalId(song.video_id));
	const canUpgradeQuality = $derived(!isLocal && playback.now?.videoId === song.video_id);
	const isUpgradedStream = $derived(
		canUpgradeQuality &&
			/\b(LOSSLESS|HI-RES|ATMOS|FLAC)\b/i.test(playback.now?.audioQuality ?? '')
	);

	async function returnToStandardStream() {
		try {
			const res = await api.upgradePlaybackQuality('STANDARD');
			toast.success(`Returned to standard audio (${res})`);
		} catch (err: unknown) {
			const msg =
				typeof err === 'string'
					? err
					: err instanceof Error
						? err.message
						: 'Failed to return to standard audio stream';
			toast.error(msg);
		}
	}
</script>

<button
	type="button"
	class="{triggerClass} {menuOpen ? 'opacity-100' : ''}"
	onmousedown={(e) => {
		e.preventDefault();
		e.stopPropagation();
	}}
	onpointerdown={(e) => e.stopPropagation()}
	onclick={openMenu}
	aria-label="Track options"
	{@attach ctxHost(openMenu)}
>
	<!-- icon swap via altIcon/showAlt — `icon` is frozen at mount -->
	<HugeiconsIcon
		icon={MoreHorizontalIcon}
		altIcon={MoreVerticalIcon}
		showAlt={linksOnly}
		class="h-4 w-4"
	/>
</button>

{#if menuOpen}
	<button
		type="button"
		data-track-menu-portal
		class="track-menu-portal fixed inset-0 z-[10000] cursor-default"
		onpointerdown={(e) => e.stopPropagation()}
		onclick={close}
		oncontextmenu={close}
		aria-label="Close menu"
		{@attach toBody}
	></button>
	<div
		role="menu"
		tabindex="-1"
		data-track-menu-portal
		class="track-menu-portal fixed z-[10001] min-w-44 animate-in rounded-lg border border-border/80 bg-popover/85 p-1 text-popover-foreground shadow-2xl backdrop-blur-2xl duration-150 fade-in-0 zoom-in-95"
		style={anchor.style}
		onpointerdown={(e) => e.stopPropagation()}
		{@attach toBody}
		{@attach fitMenu(anchor)}
	>
		{#if !linksOnly}
			<button
				class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent/10"
				onclick={(e) => run(e, () => enqueue([song], true))}
			>
				<HugeiconsIcon icon={ArrowUpNarrowWideIcon} class="h-4 w-4" /> Play next
			</button>
			<button
				class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent/10"
				onclick={(e) => run(e, () => enqueue([song], false))}
			>
				<HugeiconsIcon icon={ArrowDownWideNarrowIcon} class="h-4 w-4" /> Add to queue
			</button>
		{/if}
		<!-- Radio is the one action worth having in the player bar too (`linksOnly`): it's how you
		     say "keep going with more like this" about the song that's playing. -->
		{#if !isLocal}
			<button
				class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent/10"
				onclick={(e) => run(e, () => startRadio('song', song.video_id, song.title))}
			>
				<HugeiconsIcon icon={Radio02Icon} class="h-4 w-4" /> Start radio
			</button>
		{/if}
		<!-- In the player bar (`linksOnly`) like has its own button, which drops below lg to leave the
		     title room, so the menu carries it at that width instead. Dislike has no button of its own
		     anywhere, so it stays visible at every width. -->
		{#if !isLocal}
			<button
				class="w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent/10 {linksOnly
					? 'flex lg:hidden'
					: 'flex'}"
				onclick={(e) => run(e, () => toggleRating(song, 'like'))}
			>
				<HugeiconsIcon
					icon={ThumbsUpIcon}
					class="h-4 w-4 {rated === 'like' ? 'fill-current text-primary' : ''}"
				/>
				{rated === 'like' ? 'Remove from Liked Songs' : 'Save to Liked Songs'}
			</button>
			<button
				class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent/10"
				onclick={(e) => run(e, () => toggleRating(song, 'dislike'))}
			>
				<HugeiconsIcon
					icon={ThumbsDownIcon}
					class="h-4 w-4 {rated === 'dislike' ? 'fill-current text-foreground' : ''}"
				/>
				{rated === 'dislike' ? 'Remove dislike' : 'Dislike'}
			</button>
		{/if}
		{#if song.artist_id}
			<button
				class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent/10"
				onclick={(e) => run(e, () => goto(`/artist/${encodeURIComponent(song.artist_id!)}`))}
			>
				<HugeiconsIcon icon={UserListIcon} class="h-4 w-4" /> Go to artist
			</button>
		{/if}
		{#if song.artists && !isLocal}
			<button
				class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm text-destructive hover:bg-destructive/10"
				onclick={(e) => run(e, () => blockArtist(song.artists, song.artist_id))}
			>
				<HugeiconsIcon icon={Cancel01Icon} class="h-4 w-4" /> Block artist ({song.artists})
			</button>
		{/if}
		<!-- Local files carry no album_id (local.rs). Checked here too: a queue restored from before
		     that changed still has one on its rows, and it would open a page this menu shouldn't offer. -->
		{#if song.album_id && !isLocal}
			<button
				class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent/10"
				onclick={(e) => run(e, () => goto(`/album/${encodeURIComponent(song.album_id!)}`))}
			>
				<HugeiconsIcon icon={Vynil02Icon} class="h-4 w-4" /> Go to album
			</button>
		{/if}
		<button
			class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent/10"
			onclick={(e) =>
				run(e, () =>
					isPick
						? removePick(song.video_id)
						: addPick({
								kind: 'song',
								id: song.video_id,
								title: song.title,
								subtitle: song.artists,
								thumbnail: song.thumbnail
							})
				)}
		>
			<HugeiconsIcon icon={DashboardSquare02Icon} class="h-4 w-4" />
			{isPick ? 'Remove from shortcuts' : 'Add to shortcuts'}
		</button>
		{#if !isLocal}
			<button
				class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent/10"
				onclick={(e) => run(e, () => toggleItemLibrary(song))}
			>
				<HugeiconsIcon
					icon={BookmarkAdd02Icon}
					altIcon={BookmarkMinus02Icon}
					showAlt={inLibrary}
					class="h-4 w-4"
				/>
				{inLibrary ? 'Remove from library' : 'Save to library'}
			</button>
			<button
				class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent/10"
				onclick={(e) =>
					run(e, () =>
						openShare({
							kind: 'song',
							id: song.video_id,
							title: song.title,
							subtitle: song.artists,
							thumbnail: song.thumbnail
						})
					)}
			>
				<HugeiconsIcon icon={Share08Icon} class="h-4 w-4" /> Share
			</button>
			{#if isSongDownloaded(song.video_id)}
				<button
					class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm text-destructive hover:bg-destructive/10"
					onclick={(e) => run(e, () => deleteDownloadedSong(song.video_id))}
				>
					<HugeiconsIcon icon={Download01Icon} class="h-4 w-4" />
					Delete downloaded track
				</button>
			{:else}
				<button
					class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent/10"
					onclick={(e) => run(e, startDownload)}
				>
					<HugeiconsIcon icon={Download01Icon} class="h-4 w-4" />
					Download song
				</button>
			{/if}
			<button
				class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent/10"
				onclick={(e) =>
					run(e, () =>
						openLyricSelector({
							videoId: song.video_id,
							initialTitle: song.title,
							initialArtist: song.artists,
							album: song.album,
							duration: durationSecs(song.duration)
						})
					)}
			>
				<svg class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor">
					<path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 19V6l12-3v13M9 19c0 1.105-1.343 2-3 2s-3-.895-3-2 1.343-2 3-2 3 .895 3 2zm12-3c0 1.105-1.343 2-3 2s-3-.895-3-2 1.343-2 3-2 3 .895 3 2zM9 10l12-3" />
				</svg>
				Find lyrics...
			</button>
		{/if}
		{#if canUpgradeQuality}
			<button
				class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm text-primary hover:bg-primary/10 font-medium"
				onclick={(e) => run(e, openUpgradeQuality)}
			>
				<HugeiconsIcon icon={SparklesIcon} class="h-4 w-4 text-primary" /> Upgrade quality
			</button>
			{#if isUpgradedStream}
				<button
					class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent/10"
					onclick={(e) => run(e, returnToStandardStream)}
				>
					<HugeiconsIcon icon={ArrowTurnBackwardIcon} class="h-4 w-4" /> Return to standard audio
				</button>
			{/if}
		{/if}
		{#if linksOnly}
			<button
				class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent/10"
				onclick={(e) => run(e, () => (advancedOpen = true))}
			>
				<HugeiconsIcon icon={PreferenceVerticalIcon} class="h-4 w-4" /> Advanced
			</button>
		{/if}
		<!-- Always here, including the player bar at full width where the + button is right there:
		     people look for this in the menu and miss the icon. -->
		{#if onAdd && !isLocal}
			<button
				class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent/10"
				onclick={(e) => run(e, onAdd)}
			>
				<HugeiconsIcon icon={PlayListAddIcon} class="h-4 w-4" /> Add to playlist
			</button>
		{/if}
		{#if onRemove}
			<button
				class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm text-destructive hover:bg-destructive/10"
				onclick={(e) => run(e, onRemove)}
			>
				<HugeiconsIcon icon={PlayListRemoveIcon} class="h-4 w-4" /> {removeLabel}
			</button>
		{/if}
	</div>
{/if}

{#if linksOnly}
	<TempoPitchDialog bind:open={advancedOpen} />
{/if}
