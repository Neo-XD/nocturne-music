<script lang="ts">
	import { HugeiconsIcon } from '@hugeicons/svelte';
	import {
		PreviousIcon,
		NextIcon,
		PlayIcon,
		PauseIcon,
		ShuffleIcon,
		RepeatIcon,
		RepeatOne01Icon,
		Queue01Icon,
		Mic01Icon,
		VolumeHighIcon,
		VolumeMute02Icon,
		FavouriteIcon,
		Add01Icon,
		InfinityIcon,
		MinimizeScreenIcon,
		MusicNote01Icon,
		InformationCircleIcon,
		ArrowUp01Icon,
		ArrowDown01Icon,
		ThumbsUpIcon,
		ThumbsDownIcon,
		AudioWave02Icon
	} from '@hugeicons/core-free-icons';
	import SpeakerIcon from './SpeakerIcon.svelte';
	import { fade } from 'svelte/transition';
	import { goto } from '$app/navigation';
	import { Button } from '$lib/components/ui/button';
	import * as api from '$lib/api';
	import {
		np,
		prefs,
		playback,
		// Audio FX is always available.
		commitVolume,
		cycleRepeat,
		dragVolume,
		openAddToPlaylist,
		openMiniPlayer,
		toggleMute,
		toggleNowPlayingLike,
		wheelVolume,
		handleTogglePause,
		handleSeek,
		handleNextTrack,
		handlePrevTrack
	} from '$lib/player.svelte';
	import { thumb } from '$lib/thumb';
	import ExplicitIcon from './ExplicitIcon.svelte';
	import ArtistLine from './ArtistLine.svelte';
	import Marquee from './Marquee.svelte';
	import TrackMenu from './TrackMenu.svelte';
	import TempoPitchDialog from './TempoPitchDialog.svelte';
	import WaveformSeekbar from './WaveformSeekbar.svelte';
	import AudioQualityBadge from './AudioQualityBadge.svelte';
	import NocturneLogo from './NocturneLogo.svelte';
	import AiBadge from './AiBadge.svelte';
	import { isSongAi } from '$lib/aifilter.svelte';

	let {
		onToggleQueue,
		queueOpen,
		onToggleLyrics,
		lyricsOpen,
		onToggleDevices,
		devicesOpen = false,
		onToggleNowPlayingSidebar
	}: {
		onToggleQueue: () => void;
		queueOpen: boolean;
		onToggleLyrics: () => void;
		lyricsOpen: boolean;
		onToggleDevices?: () => void;
		devicesOpen?: boolean;
		onToggleNowPlayingSidebar?: () => void;
	} = $props();

	// Pop the heart once when the user favourites (not when un-favouriting). Reset on animation end
	// so the next like can replay it.
	let justLiked = $state(false);
	let fxOpen = $state(false);

	const fxActive = $derived(
		Math.abs(playback.speed - 1) > 0.01 ||
			playback.semitones !== 0 ||
			playback.reverb > 0.005 ||
			playback.vocalReduction > 0.005
	);

	function toggleLike() {
		if (playback.rating !== 'like') justLiked = true;
		toggleNowPlayingLike();
	}

	async function toggleDislike() {
		const next = playback.rating === 'dislike' ? 'indifferent' : 'dislike';
		playback.rating = next;
		if (playback.now?.videoId) {
			try {
				await api.rate(playback.now.videoId, next);
			} catch (e) {
				console.error('Failed to set rating:', e);
			}
		}
	}

	const fmt = (secs: number) => {
		if (!secs || secs < 0) return '0:00';
		const t = Math.floor(secs);
		const h = Math.floor(t / 3600);
		const m = Math.floor((t % 3600) / 60);
		const s = t % 60;
		const mm = h ? m.toString().padStart(2, '0') : `${m}`;
		return `${h ? `${h}:` : ''}${mm}:${s.toString().padStart(2, '0')}`;
	};

	const shuffleOn = $derived(playback.queue.shuffle ?? false);
	const repeat = $derived(playback.queue.repeat ?? 'off');

	// The current track was appended by autoplay → show the subtle ∞ badge next to the title.
	// Matched against the now-playing videoId so a transient queue/now-playing mismatch (mid
	// gapless advance) can't flash the badge on the wrong song.
	const autoplayTrack = $derived.by(() => {
		const cur = playback.queue.items[playback.queue.currentIndex];
		return !!cur?.autoplay && cur.video_id === playback.now?.videoId;
	});

	// The ⋮ menu needs the full SongItem — NowPlaying carries no album_id. Take it from the queue
	// row, matched on videoId so a mid-advance mismatch can't point the menu at the wrong song.
	const currentSong = $derived.by(() => {
		const cur = playback.queue.items[playback.queue.currentIndex];
		return cur?.video_id === playback.now?.videoId ? cur : null;
	});

	// The title links to the song's album (there is no per-song page). Local files carry no
	// album_id, so their title stays plain text.
	const albumId = $derived(
		currentSong && !api.isLocalId(currentSong.video_id) ? currentSong.album_id : undefined
	);

	// Seek: while dragging, hold a local value so incoming mpv position ticks can't yank the thumb
	// back under the pointer; only invoke the (expensive) seek on release.
	let seekDrag = $state<number | null>(null);
	const shownPosition = $derived(seekDrag ?? playback.position);

	function onSeekInput(e: Event) {
		seekDrag = Number((e.target as HTMLInputElement).value);
	}
	function onSeekCommit(e: Event) {
		const v = Number((e.target as HTMLInputElement).value);
		seekDrag = null;
		handleSeek(v);
	}

	const onVolume = (e: Event) => dragVolume(Number((e.target as HTMLInputElement).value));
	const onVolumeCommit = (e: Event) => commitVolume(Number((e.target as HTMLInputElement).value));
	const volumePct = $derived(
		`${Math.round(playback.volume)}\u00a0%`
	);

	const isControl = (t: EventTarget | null) =>
		!!(t as HTMLElement | null)?.closest?.(
			'button, a, input, [role="button"], [role="slider"], .group\\/waveform, [data-no-bar-click]'
		);

	// Dragging a slider past its end and releasing outside it retargets the click at the bar (the
	// click lands on the common ancestor of press and release), which used to toggle the view.
	// So judge by where the press started, not where the release happened.
	let pressedControl = false;

	// Anywhere on the bar that isn't a control opens (or closes) the now-playing view: the bar is
	// what's left of it once it's minimised, so it's the way back in. Deliberately no pointer
	// cursor, because this is the whole bar, not a button, and every real button keeps its own click.
	function onBarClick(e: MouseEvent) {
		if (pressedControl || isControl(e.target) || !playback.now) return;
		np.open = !np.open;
	}
</script>

{#snippet audioQualityBadge()}
	<AudioQualityBadge
		quality={playback.now?.audioQuality}
		size={prefs.appLayout === 'applemusic' ? 'xs' : 'sm'}
	/>
{/snippet}

<!-- The chevron button below is the keyboard equivalent of clicking the bar, so the bar itself
     stays a plain region rather than becoming a focusable control wrapping every other control. -->
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions, a11y_no_noninteractive_element_interactions -->
<footer
	data-player-bar
	onpointerdown={(e) => (pressedControl = isControl(e.target))}
	onclick={onBarClick}
	class="transition-all duration-300 ease-out select-none {prefs.appLayout === 'applemusic'
		? 'relative flex h-14 items-center justify-between gap-2.5 px-4 rounded-full border border-border/70 dark:border-white/[0.14] bg-card/78 dark:bg-[#18181b]/74 shadow-[0_14px_38px_rgba(0,0,0,0.38)] backdrop-blur-2xl w-full ' + (playback.now ? 'max-w-[668px]' : 'max-w-[380px]')
		: prefs.floatingPlayerBar
			? 'app-floating-panel mx-2 mb-2 rounded-2xl border border-border/70 bg-card/80 shadow-2xl backdrop-blur-xl flex items-center gap-2 px-2 py-2.5 sm:gap-4 sm:px-4 sm:py-3'
			: 'border-t border-border/60 bg-card flex items-center gap-2 px-2 py-2.5 sm:gap-4 sm:px-4 sm:py-3'}"
>
	{#if prefs.appLayout === 'applemusic'}
		<!-- BitChord / Sonora 56px Frosted Glass Capsule -->
		<div class="flex h-full w-full items-center justify-between gap-2.5" data-ctx>
			<!-- Left: Glyph-only transport (shuffle | prev · play · next | repeat) -->
			<div class="flex items-center gap-0.5 shrink-0">
				{#if prefs.visibleIcons.playerbar.shuffle}
					<button
						type="button"
						onclick={() => api.toggleShuffle()}
						aria-label="Shuffle"
						aria-pressed={shuffleOn}
						title={shuffleOn ? 'Shuffle on' : 'Shuffle'}
						class="hidden sm:flex h-7 w-7 items-center justify-center rounded-full transition-all duration-150 hover:text-foreground active:scale-90 cursor-pointer {shuffleOn ? 'text-primary' : 'text-muted-foreground'}"
					>
						<HugeiconsIcon icon={ShuffleIcon} class="h-4 w-4" />
					</button>
				{/if}
				<button
					type="button"
					onclick={() => handlePrevTrack()}
					aria-label="Previous"
					title="Previous"
					class="flex h-7 w-7 items-center justify-center rounded-full text-foreground/80 transition-all duration-150 hover:text-foreground active:scale-90 cursor-pointer"
				>
					<HugeiconsIcon icon={PreviousIcon} class="h-4.5 w-4.5" />
				</button>
				<button
					type="button"
					onclick={() => handleTogglePause()}
					aria-label={playback.paused ? 'Play' : 'Pause'}
					title={playback.paused ? 'Play' : 'Pause'}
					class="flex h-8 w-8 items-center justify-center rounded-full text-foreground transition-all duration-150 hover:scale-110 active:scale-90 cursor-pointer"
				>
					<HugeiconsIcon icon={PauseIcon} altIcon={PlayIcon} showAlt={playback.paused} class="h-5 w-5" />
				</button>
				<button
					type="button"
					onclick={() => handleNextTrack()}
					aria-label="Next"
					title="Next"
					class="flex h-7 w-7 items-center justify-center rounded-full text-foreground/80 transition-all duration-150 hover:text-foreground active:scale-90 cursor-pointer"
				>
					<HugeiconsIcon icon={NextIcon} class="h-4.5 w-4.5" />
				</button>
				{#if prefs.visibleIcons.playerbar.repeat}
					<button
						type="button"
						onclick={cycleRepeat}
						aria-label="Repeat: {repeat}"
						aria-pressed={repeat !== 'off'}
						title="Repeat: {repeat}"
						class="hidden sm:flex h-7 w-7 items-center justify-center rounded-full transition-all duration-150 hover:text-foreground active:scale-90 cursor-pointer {repeat !== 'off' ? 'text-primary' : 'text-muted-foreground'}"
					>
						<HugeiconsIcon
							icon={RepeatIcon}
							altIcon={RepeatOne01Icon}
							showAlt={repeat === 'one'}
							class="h-4 w-4"
						/>
					</button>
				{/if}
			</div>

			<!-- Center LCD: 34px artwork + title/artist + integrated bottom scrubber -->
			{#if playback.now}
				<div class="group/lcd flex min-w-0 flex-1 items-center gap-2.5 px-1">
					{#if playback.now?.thumbnail}
						<img
							src={thumb(playback.now.thumbnail, 100)}
							alt=""
							class="size-[34px] shrink-0 rounded-lg object-cover shadow-sm"
						/>
					{:else}
						<div class="flex size-[34px] shrink-0 items-center justify-center rounded-lg bg-muted/70 text-muted-foreground/60">
							<HugeiconsIcon icon={MusicNote01Icon} class="h-4 w-4" />
						</div>
					{/if}
					<div class="min-w-0 flex-1 flex flex-col justify-center">
						<div class="flex items-center justify-between gap-1.5 min-w-0">
							<div class="flex items-center gap-1 min-w-0">
								<Marquee text={playback.now?.title ?? ''} class="text-[12.5px] font-semibold leading-tight truncate" />
								{#if playback.now}
									<AiBadge verdict={isSongAi({ artists: playback.now.artists ?? '', artist_runs: playback.now.artistRuns })} />
								{/if}
								{@render audioQualityBadge()}
							</div>
							<span class="hidden sm:inline shrink-0 text-[10px] font-mono text-muted-foreground/80 tabular-nums">
								{fmt(shownPosition)} / {fmt(playback.duration)}
							</span>
						</div>
						<ArtistLine
							runs={playback.now?.artistRuns}
							text={playback.now?.artists ?? ''}
							marquee
							class="block truncate text-[11px] leading-tight text-muted-foreground"
						/>
						<!-- Integrated scrubber inside the LCD column -->
						<div
							class="group/scrub relative mt-1 flex h-2 items-center cursor-pointer"
							data-no-bar-click
						>
							<div class="relative h-[3px] w-full overflow-hidden rounded-full bg-foreground/15 transition-[height] duration-150 group-hover/scrub:h-[5px]">
								<div
									class="h-full rounded-full bg-primary transition-[width] duration-75"
									style="width: {playback.duration ? (shownPosition / playback.duration) * 100 : 0}%"
								></div>
							</div>
							<input
								type="range"
								class="absolute inset-0 opacity-0 cursor-pointer w-full h-full"
								min="0"
								max={playback.duration || 0}
								value={shownPosition}
								oninput={onSeekInput}
								onchange={onSeekCommit}
								aria-label="Seek"
							/>
						</div>
					</div>
				</div>
			{:else}
				<div class="flex flex-1 items-center justify-center gap-2 text-xs text-muted-foreground/70">
					<NocturneLogo class="h-5 w-5 opacity-70 pointer-events-none" />
					<span>Not playing</span>
				</div>
			{/if}

			<!-- Right: Glyph-only utility cluster (FX, Lyrics, Queue, Volume, Expand) -->
			<div class="flex items-center gap-0.5 shrink-0">
				<button
					type="button"
					onclick={() => (fxOpen = !fxOpen)}
					aria-label="Audio effects"
					aria-expanded={fxOpen}
					title="Audio effects & presets"
					class="relative flex h-7 w-7 items-center justify-center rounded-full transition-all duration-150 hover:text-foreground active:scale-90 cursor-pointer {fxOpen || fxActive ? 'text-primary' : 'text-muted-foreground'}"
				>
					<HugeiconsIcon icon={AudioWave02Icon} class="h-4 w-4" />
					{#if fxActive}
						<span class="absolute bottom-0.5 left-1/2 -translate-x-1/2 size-1 rounded-full bg-primary pointer-events-none"></span>
					{/if}
				</button>
				{#if prefs.visibleIcons.playerbar.lyrics}
					<button
						type="button"
						onclick={onToggleLyrics}
						aria-label="Toggle lyrics"
						title={playback.karaoke ? 'Lyrics (Karaoke active)' : 'Lyrics'}
						class="relative flex h-7 w-7 items-center justify-center rounded-full transition-all duration-150 hover:text-foreground active:scale-90 cursor-pointer {lyricsOpen ? 'text-primary' : 'text-muted-foreground'}"
					>
						<HugeiconsIcon icon={Mic01Icon} class="h-4 w-4" />
						{#if playback.karaoke}
							<span class="absolute bottom-0.5 left-1/2 -translate-x-1/2 size-1 rounded-full bg-primary pointer-events-none"></span>
						{/if}
					</button>
				{/if}
				{#if prefs.visibleIcons.playerbar.queue}
					<button
						type="button"
						onclick={onToggleQueue}
						aria-label="Toggle queue"
						title="Queue"
						class="flex h-7 w-7 items-center justify-center rounded-full transition-all duration-150 hover:text-foreground active:scale-90 cursor-pointer {queueOpen ? 'text-primary' : 'text-muted-foreground'}"
					>
						<HugeiconsIcon icon={Queue01Icon} class="h-4 w-4" />
					</button>
				{/if}
				{#if prefs.visibleIcons.playerbar.volume}
					<div class="group/vol relative hidden items-center gap-1 md:flex pl-0.5">
						<button
							type="button"
							class="flex h-7 w-7 items-center justify-center rounded-full text-muted-foreground transition-all duration-150 hover:text-foreground active:scale-90 cursor-pointer"
							onclick={toggleMute}
							aria-label={playback.volume === 0 ? 'Unmute' : 'Mute'}
						>
							<HugeiconsIcon
								icon={VolumeHighIcon}
								altIcon={VolumeMute02Icon}
								showAlt={playback.volume === 0}
								class="h-4 w-4"
							/>
						</button>
						<input
							type="range"
							class="range w-16 h-1"
							style="--pct:{playback.volume}%"
							min="0"
							max="100"
							value={playback.volume}
							oninput={onVolume}
							onchange={onVolumeCommit}
							onwheel={wheelVolume}
							aria-label="Volume"
							aria-valuetext={volumePct}
						/>
					</div>
				{/if}
				{#if prefs.visibleIcons.playerbar.fullscreen && playback.now}
					<button
						type="button"
						onclick={() => {
							np.open = !np.open;
							if (np.open) np.sidebarOpen = false;
						}}
						aria-label={np.open ? 'Minimise player' : 'Open player'}
						title={np.open ? 'Minimise player' : 'Open Now Playing'}
						class="flex h-7 w-7 items-center justify-center rounded-full text-muted-foreground transition-all duration-150 hover:text-foreground active:scale-90 cursor-pointer"
					>
						<HugeiconsIcon
							icon={ArrowUp01Icon}
							altIcon={ArrowDown01Icon}
							showAlt={np.open}
							class="h-4 w-4"
						/>
					</button>
				{/if}
			</div>
		</div>

	{:else}
		<!-- Now playing. data-ctx: right-clicking the cover or the title opens the ⋮ menu for the track
	     that's playing (not the buttons beside them — those keep their own meaning). -->
	<div class="flex min-w-0 flex-1 items-center gap-3" data-ctx>
		{#key playback.now?.videoId}
			{#if playback.now?.thumbnail}
				<img
					src={thumb(playback.now.thumbnail, 120)}
					alt=""
					style="max-width:none"
					class="h-12 w-12 shrink-0 rounded-lg object-cover"
					in:fade={{ duration: 250 }}
				/>
			{:else}
				<div
					class="flex h-12 w-12 shrink-0 items-center justify-center rounded-lg bg-muted text-muted-foreground/50"
				>
					<HugeiconsIcon icon={MusicNote01Icon} class="h-5 w-5" />
				</div>
			{/if}
		{/key}
		<div class="min-w-0">
			<div class="flex items-center gap-1.5">
				{#snippet title()}
					<Marquee
						text={playback.now?.title ?? 'Nothing playing'}
						class="text-sm font-medium"
					/>
				{/snippet}
				<!-- The button wraps the whole marquee rather than the text inside it: mid-scroll the
				     visible half of the line is the inert trailing copy, so a button around the text
				     itself is only clickable while the original copy is on screen. The underline goes
				     on the spans, not the button: text-decoration doesn't reach the trailing copy,
				     which is absolutely positioned. -->
				{#if albumId}
					<button
						class="min-w-0 cursor-pointer text-left hover:[&_span]:underline"
						onclick={() => goto(`/album/${encodeURIComponent(albumId)}`)}
					>
						{@render title()}
					</button>
				{:else}
					{@render title()}
				{/if}
				{#if playback.now}
					<AiBadge verdict={isSongAi({ artists: playback.now.artists ?? '', artist_runs: playback.now.artistRuns })} />
				{/if}
				{#if autoplayTrack}
					<span
						class="shrink-0 text-muted-foreground"
						title="Playing similar music (Autoplay)"
						in:fade={{ duration: 200 }}
					>
						<HugeiconsIcon icon={InfinityIcon} class="h-3.5 w-3.5" />
					</span>
				{/if}
			</div>
			<div class="flex items-center gap-1.5 min-w-0">
				{#if playback.now?.explicit}
					<ExplicitIcon class="h-3 w-3 shrink-0" />
				{/if}
				<ArtistLine
					runs={playback.now?.artistRuns}
					text={playback.now?.artists ?? ''}
					marquee
					class="block max-w-full text-xs text-muted-foreground"
				/>
			</div>
			{@render audioQualityBadge()}
		</div>
		{#if playback.now}
			<div class="flex items-center">
				<!-- A local file has no YouTube identity (see api.isLocalId): nothing to like, and no
				     YTM playlist to add it to. Below lg both drop and the ⋮ menu carries them instead:
				     on a narrow window three buttons here leave the title almost no room. lg, not md:
				     the window's minWidth is 900 (tauri.conf.json), so md never fires. -->
				{#if !api.isLocalId(playback.now.videoId)}
					{#if prefs.visibleIcons.playerbar.like}
						<Button
							variant="ghost"
							size="icon-sm"
							class="hidden lg:inline-flex"
							onclick={toggleLike}
							aria-label="Like"
						>
							<span
								class="inline-flex"
								class:animate-heart-pop={justLiked}
								onanimationend={() => (justLiked = false)}
							>
								<HugeiconsIcon
									icon={FavouriteIcon}
									class="h-4 w-4 {playback.rating === 'like' ? 'fill-current text-primary' : 'text-muted-foreground'}"
								/>
							</span>
						</Button>
					{/if}
					<Button
						variant="ghost"
						size="icon-sm"
						class="hidden lg:inline-flex"
						onclick={() => {
							const now = playback.now!;
							openAddToPlaylist({
								video_id: now.videoId,
								title: now.title,
								artists: now.artists,
								artist_id: now.artistId,
								thumbnail: now.thumbnail,
								duration: now.duration
							});
						}}
						aria-label="Add to playlist"
					>
						<HugeiconsIcon icon={Add01Icon} class="h-4 w-4 text-muted-foreground" />
					</Button>
				{/if}
				{#if currentSong}
					<TrackMenu
						song={currentSong}
						linksOnly
						onAdd={() => openAddToPlaylist(currentSong!)}
						triggerClass="inline-flex size-8 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition hover:bg-muted hover:text-foreground"
					/>
				{/if}
			</div>
		{/if}
	</div>

	<!-- Transport -->
	<div class="flex flex-[1.5] flex-col items-center gap-1">
		<div class="flex items-center gap-1">
			{#if prefs.visibleIcons.playerbar.shuffle}
				<Button
					variant="ghost"
					size="icon-sm"
					onclick={() => api.toggleShuffle()}
					aria-label="Shuffle"
					aria-pressed={shuffleOn}
					class="relative"
				>
					<HugeiconsIcon
						icon={ShuffleIcon}
						class="h-4 w-4 {shuffleOn ? 'text-primary' : 'text-muted-foreground'}"
					/>
					{#if shuffleOn}
						<span class="absolute bottom-0.5 left-1/2 -translate-x-1/2 size-1 rounded-full bg-primary pointer-events-none"></span>
					{/if}
				</Button>
			{/if}
			<Button variant="ghost" size="icon-sm" onclick={() => handlePrevTrack()} aria-label="Previous">
				<HugeiconsIcon icon={PreviousIcon} class="h-5 w-5" />
			</Button>
			<Button
				variant="default"
				size="icon"
				class="rounded-full"
				onclick={() => handleTogglePause()}
				aria-label="Play/pause"
			>
				<!-- HugeiconsIcon only re-renders `altIcon`/`showAlt`, not `icon` (frozen at mount) —
			     so toggle via showAlt, not a ternary on `icon`. -->
			<HugeiconsIcon
				icon={PauseIcon}
				altIcon={PlayIcon}
				showAlt={playback.paused}
				class="h-5 w-5"
			/>
			</Button>
			<Button variant="ghost" size="icon-sm" onclick={() => handleNextTrack()} aria-label="Next">
				<HugeiconsIcon icon={NextIcon} class="h-5 w-5" />
			</Button>
			{#if prefs.visibleIcons.playerbar.repeat}
				<Button
					variant="ghost"
					size="icon-sm"
					onclick={cycleRepeat}
					aria-label="Repeat: {repeat}"
					aria-pressed={repeat !== 'off'}
					class="relative"
				>
					<!-- icon swap via altIcon/showAlt — `icon` is frozen at mount (see play/pause above) -->
					<HugeiconsIcon
						icon={RepeatIcon}
						altIcon={RepeatOne01Icon}
						showAlt={repeat === 'one'}
						class="h-4 w-4 {repeat !== 'off' ? 'text-primary' : 'text-muted-foreground'}"
					/>
					{#if repeat !== 'off'}
						<span class="absolute bottom-0.5 left-1/2 -translate-x-1/2 size-1 rounded-full bg-primary pointer-events-none"></span>
					{/if}
				</Button>
			{/if}
		</div>
		<div class="flex w-full max-w-md items-center gap-2 text-xs text-muted-foreground">
			<span class="tabular-nums">{fmt(shownPosition)}</span>
			{#if prefs.waveformSeekbar}
				<!-- svelte-ignore a11y_click_events_have_key_events -->
				<!-- svelte-ignore a11y_no_static_element_interactions -->
				<div class="flex-1" data-no-bar-click onclick={(e) => e.stopPropagation()} onpointerdown={(e) => e.stopPropagation()}>
					<WaveformSeekbar
						position={shownPosition}
						duration={playback.duration}
						height={18}
						barCount={60}
						onSeek={(v) => (seekDrag = v)}
						onCommit={(v) => {
							seekDrag = null;
							handleSeek(v);
						}}
					/>
				</div>
			{:else}
				<input
					type="range"
					class="range flex-1"
					style="--pct:{playback.duration ? (shownPosition / playback.duration) * 100 : 0}%"
					min="0"
					max={playback.duration || 0}
					value={shownPosition}
					oninput={onSeekInput}
					onchange={onSeekCommit}
					aria-label="Seek"
				/>
			{/if}
			<span class="tabular-nums">{fmt(playback.duration)}</span>
		</div>
	</div>

	<!-- Volume + queue -->
	<div class="flex flex-1 items-center justify-end gap-2">
		<!-- Volume is the first control to drop on a narrow window (OS volume still works). -->
		{#if prefs.visibleIcons.playerbar.volume}
			<div class="group/vol relative hidden items-center gap-1 md:flex">
				<Button
					variant="ghost"
					size="icon-sm"
					class="text-muted-foreground"
					onclick={toggleMute}
					aria-label={playback.volume === 0 ? 'Unmute' : 'Mute'}
				>
					<!-- icon swap via altIcon/showAlt — `icon` is frozen at mount (see play/pause above) -->
					<HugeiconsIcon
						icon={VolumeHighIcon}
						altIcon={VolumeMute02Icon}
						showAlt={playback.volume === 0}
						class="h-4 w-4"
					/>
				</Button>
				<input
					type="range"
					class="range w-24"
					style="--pct:{playback.volume}%"
					min="0"
					max="100"
					value={playback.volume}
					oninput={onVolume}
					onchange={onVolumeCommit}
					onwheel={wheelVolume}
					aria-label="Volume"
					aria-valuetext={volumePct}
				/>
				<span
					class="pointer-events-none invisible absolute end-full me-1 whitespace-nowrap text-xs text-muted-foreground tabular-nums group-hover/vol:visible group-focus-within/vol:visible"
					aria-hidden="true">{volumePct}</span
				>
			</div>
		{/if}
		<!-- One cluster, so they sit tighter to each other than to the volume slider. -->
		<div class="flex items-center gap-0.5">
			{#if prefs.visibleIcons.playerbar.info}
				<Button
					variant={np.sidebarOpen ? 'secondary' : 'ghost'}
					size="icon-sm"
					onclick={() => {
						if (onToggleNowPlayingSidebar) {
							onToggleNowPlayingSidebar();
						} else {
							np.sidebarOpen = !np.sidebarOpen;
							if (np.sidebarOpen) np.open = false;
						}
					}}
					aria-label="Now playing view"
					title="Now playing view"
				>
					<HugeiconsIcon icon={InformationCircleIcon} class="h-5 w-5" />
				</Button>
			{/if}
			{#if prefs.visibleIcons.playerbar.miniPlayer}
				<Button variant="ghost" size="icon-sm" onclick={openMiniPlayer} aria-label="Mini player">
					<HugeiconsIcon icon={MinimizeScreenIcon} class="h-5 w-5" />
				</Button>
			{/if}
			<Button
				variant={fxOpen ? 'secondary' : 'ghost'}
				size="icon-sm"
				onclick={() => (fxOpen = !fxOpen)}
				aria-label="Audio effects"
				aria-expanded={fxOpen}
				title="Audio effects & presets"
				class="relative"
			>
				<HugeiconsIcon
					icon={AudioWave02Icon}
					class="h-5 w-5 {fxActive ? 'text-primary' : ''}"
				/>
				{#if fxActive}
					<span class="absolute bottom-0.5 left-1/2 -translate-x-1/2 size-1 rounded-full bg-primary pointer-events-none"></span>
				{/if}
			</Button>
			{#if prefs.visibleIcons.playerbar.lyrics}
				<Button
					variant={lyricsOpen ? 'secondary' : 'ghost'}
					size="icon-sm"
					onclick={onToggleLyrics}
					aria-label="Toggle lyrics"
					title={playback.karaoke ? 'Lyrics (Karaoke active)' : undefined}
					class="relative"
				>
					<HugeiconsIcon icon={Mic01Icon} class="h-5 w-5" />
					{#if playback.karaoke}
						<span class="absolute bottom-0.5 left-1/2 -translate-x-1/2 size-1 rounded-full bg-primary pointer-events-none"></span>
					{/if}
				</Button>
			{/if}
			{#if prefs.visibleIcons.playerbar.queue}
				<Button
					variant={queueOpen ? 'secondary' : 'ghost'}
					size="icon-sm"
					onclick={onToggleQueue}
					aria-label="Toggle queue"
				>
					<HugeiconsIcon icon={Queue01Icon} class="h-5 w-5" />
				</Button>
			{/if}
			{#if onToggleDevices && prefs.visibleIcons.playerbar.devices}
				<Button
					variant={devicesOpen ? 'secondary' : 'ghost'}
					size="icon-sm"
					onclick={onToggleDevices}
					aria-label="Connect to a device"
					title="Connect to a device"
				>
					<SpeakerIcon class="h-5 w-5" />
				</Button>
			{/if}
			<!-- The keyboard (and discoverable) way in and out of the now-playing view; clicking the
			     bar's empty space does the same thing. -->
			{#if prefs.visibleIcons.playerbar.fullscreen}
				<Button
					variant="ghost"
					size="icon-sm"
					onclick={() => {
						np.open = !np.open;
						if (np.open) np.sidebarOpen = false;
					}}
					aria-label={np.open ? 'Minimise player' : 'Open player'}
					aria-expanded={np.open}
				>
					<!-- icon swap via altIcon/showAlt — `icon` is frozen at mount (see play/pause above) -->
					<HugeiconsIcon
						icon={ArrowUp01Icon}
						altIcon={ArrowDown01Icon}
						showAlt={np.open}
						class="h-5 w-5"
					/>
				</Button>
			{/if}
		</div>
	</div>
	{/if}
</footer>

<TempoPitchDialog bind:open={fxOpen} />
