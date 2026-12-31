<script lang="ts">
	import { untrack, onMount, type Snippet } from 'svelte';
	import { open } from '@tauri-apps/plugin-dialog';
	import { mode, setMode, userPrefersMode } from 'mode-watcher';
	import { HugeiconsIcon } from '@hugeicons/svelte';
	import {
		Cancel01Icon,
		Settings02Icon,
		PaintBoardIcon,
		PlayCircleIcon,
		Database02Icon,
		InformationCircleIcon,
		ViewIcon,
		ViewOffSlashIcon,
		Refresh01Icon,
		Link04Icon,
		KeyboardIcon,
		ArrowUp01Icon,
		ArrowDown01Icon,
		ArrowRight01Icon,
		Mic01Icon,
		RotateLeft01Icon,
		FlashIcon,
		CpuIcon,
		ComputerIcon,
		Sun01Icon,
		Moon02Icon,
		SmartPhone01Icon,
		CheckmarkCircle02Icon,
		Wifi01Icon,
		FavouriteIcon,
		Edit02Icon,
		Delete02Icon,
		Tick02Icon,
		SquareIcon,
		MinimizeScreenIcon
	} from '@hugeicons/core-free-icons';
	import ThemeMock from '$lib/components/ThemeMock.svelte';
	import { thumb } from '$lib/thumb';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Switch } from '$lib/components/ui/switch';
	import { aiFilter, setAiHideEnabled, setAiAutoSkip } from '$lib/aifilter.svelte';
	import { Slider } from '$lib/components/ui/slider';
	import { Alert, AlertDescription } from '$lib/components/ui/alert';
	import * as Dialog from '$lib/components/ui/dialog';
	import * as Select from '$lib/components/ui/select';
	import * as api from '$lib/api';
	import QRCode from 'qrcode';
	import { link, applyLinkState } from '$lib/link.svelte';
	import {
		prefs,
		ui,
		toast,
		setFloatingTopBar,
		setFloatingSidebarLeft,
		setFloatingSidebarRight,
		setFloatingPlayerBar,
		setShowAudioQuality,
		setDolbyAtmos,
		setWaveformSeekbar,
		setPcAudioRecognition,
		setHomeInSidebar,
		setVisibleIcon,
		setCustomizationMode,
		setLyricsAnimationStyle,
		setOnRepeatLimit,
		setAnimatedAlbumArt,
		setHideChineseTranslationsForEnglish,
		setVideoQuality,
		VIDEO_QUALITY_OPTIONS,
		LYRICS_ANIMATION_OPTIONS,
		blockedArtists,
		unblockArtist,
		playback,
		setAppLayout,
		APP_LAYOUT_PRESETS,
		type AppLayoutMode,
		setFullscreenLayout,
		FULLSCREEN_LAYOUT_PRESETS,
		setBeatReactiveBg
	} from '$lib/player.svelte';
	import DiscordSettings from '$lib/components/DiscordSettings.svelte';
	import DiscordIcon from '$lib/components/DiscordIcon.svelte';
	import ScrobbleSettings from '$lib/components/ScrobbleSettings.svelte';
	import LastFmIcon from '$lib/components/LastFmIcon.svelte';
	import GlobalHotkeysSettings from '$lib/components/GlobalHotkeysSettings.svelte';
	import {
		formatKey,
		keybindings,
		setKeybinding,
		resetKeybindings,
		normalizeEvent,
		SHORTCUT_DEFINITIONS,
		type ShortcutAction,
		MOD
	} from '$lib/shortcuts.svelte';
	import ColorPicker from '$lib/components/ColorPicker.svelte';
	import Changelog from '$lib/components/Changelog.svelte';
	import AppleIcon from '$lib/components/icons/AppleIcon.svelte';
	import SpotifyIcon from '$lib/components/icons/SpotifyIcon.svelte';
	import NocturneIcon from '$lib/components/icons/NocturneIcon.svelte';
	import NocturneLogo from '$lib/components/NocturneLogo.svelte';
	import * as Popover from '$lib/components/ui/popover';
	import {
		THEMES,
		FONTS,
		theme,
		appearance,
		setAppearance,
		custom,
		effective,
		applyTheme,
		pushLook,
		toggleGlassyTheme,
		setCustom,
		resetCustom,
		isDefaultCustom,
		onAccent,
		readBack,
		familyName,
		fontAvailable,
		fileFonts,
		fileFamily,
		addFontFile,
		removeFontFile,
		registerFontFiles,
		type Custom,
		type ThemeId
	} from '$lib/theme.svelte';
	import {
		updateState,
		checkForUpdatesInteractive,
		installUpdate,
		openDownloadPage
	} from '$lib/updater.svelte';
	import { goto } from '$app/navigation';
	import { t } from '$lib/i18n.svelte';
	import { limusic } from '$lib/limusic.svelte';
	import { listDrafts } from '$lib/lyricsedit';
	import LimusicAccountSettings from '$lib/components/LimusicAccountSettings.svelte';
	import LimusicSubmissions from '$lib/components/LimusicSubmissions.svelte';
	import LyricsDraftsDialog from '$lib/components/LyricsDraftsDialog.svelte';
	import AutomaticBackupSettings from '$lib/components/AutomaticBackupSettings.svelte';
	import { getVersion } from '@tauri-apps/api/app';

	let draftsOpen = $state(false);
	let draftCount = $state(0);

	type TabId = 'general' | 'themes' | 'playback' | 'addons' | 'discord' | 'scrobbling' | 'sync' | 'performance' | 'lyrics' | 'contributing' | 'keybindings' | 'data' | 'about';
	type TabSection = 'App' | 'Audio & Playback' | 'Integrations' | 'System';
	const TABS: { id: TabId; section: TabSection; label: string; hint: string; icon?: typeof Settings02Icon; customIcon?: any }[] = [
		{ id: 'general', section: 'App', label: 'General', hint: 'History, integrations and how the app starts.', icon: Settings02Icon },
		{ id: 'themes', section: 'App', label: 'Appearance', hint: 'Colors, fonts and the player view.', icon: PaintBoardIcon },
		{ id: 'keybindings', section: 'App', label: 'Keybindings', hint: 'In-app shortcuts and system-wide global hotkeys.', icon: KeyboardIcon },
		{ id: 'playback', section: 'Audio & Playback', label: 'Playback', hint: 'Quality, queue behaviour and stream clients.', icon: PlayCircleIcon },
		{ id: 'lyrics', section: 'Audio & Playback', label: 'Lyrics', hint: 'Provider priority, sources and synchronization.', icon: Mic01Icon },
		{ id: 'contributing', section: 'Audio & Playback', label: 'Contribute', hint: '', icon: Edit02Icon },
		{ id: 'addons', section: 'Audio & Playback', label: 'Streaming Addons', hint: 'Community extensions to resolve FLAC, Hi-Res, and Dolby Atmos audio.', icon: Link04Icon },
		{ id: 'sync', section: 'Integrations', label: 'Nocturne Sync', hint: 'Pair and control playback across PC and mobile devices.', icon: Wifi01Icon },
		{ id: 'discord', section: 'Integrations', label: 'Discord RPC', hint: 'Rich presence, custom activity text and live preview.', customIcon: DiscordIcon },
		{ id: 'scrobbling', section: 'Integrations', label: 'Scrobbling', hint: 'What Last.fm & ListenBrainz get, timing rules and edits.', customIcon: LastFmIcon },
		{ id: 'performance', section: 'System', label: 'Performance', hint: 'RAM usage, graphics, animation speed and resource optimizations.', icon: FlashIcon },
		{ id: 'data', section: 'System', label: 'Data & storage', hint: 'Network and cached files.', icon: Database02Icon },
		{ id: 'about', section: 'System', label: 'About', hint: 'Version, updates and what changed.', icon: InformationCircleIcon }
	];
	const TAB_SECTIONS: TabSection[] = ['App', 'Audio & Playback', 'Integrations', 'System'];

	interface SettingSearchEntry {
		tab: TabId;
		title: string;
		keywords: string;
	}

	const SETTINGS_INDEX: SettingSearchEntry[] = [
		{ tab: 'general', title: 'Language & Region', keywords: 'locale translation country' },
		{ tab: 'general', title: 'Launch on startup', keywords: 'autostart boot login windows' },
		{ tab: 'general', title: 'Close to system tray', keywords: 'minimize background hide' },
		{ tab: 'general', title: 'Update banner', keywords: 'updater notifications releases' },
		{ tab: 'general', title: 'Desktop notifications', keywords: 'track change alerts toast' },
		{ tab: 'themes', title: 'Theme & Accent Color', keywords: 'dark light glassy custom colors' },
		{ tab: 'themes', title: 'App Layout', keywords: 'nocturne apple music floating sidebar' },
		{ tab: 'themes', title: 'Fullscreen Player Layout', keywords: 'spotify nocturne fullscreen' },
		{ tab: 'themes', title: 'Fonts & Typography', keywords: 'heading body lyrics font' },
		{ tab: 'themes', title: 'Animated Album Art', keywords: 'canvas cover motion' },
		{ tab: 'themes', title: 'Waveform Seekbar', keywords: 'progress bar scrubber' },
		{ tab: 'playback', title: 'Audio Quality', keywords: 'high low lossless flac opus bitrate' },
		{ tab: 'playback', title: 'Crossfade & Automix', keywords: 'gapless transition fade' },
		{ tab: 'playback', title: 'Audio Normalization', keywords: 'loudness replaygain volume' },
		{ tab: 'playback', title: 'Equalizer (EQ)', keywords: 'bass treble bands preamp' },
		{ tab: 'playback', title: 'Auto-pause when other apps play audio', keywords: 'external media ducking' },
		{ tab: 'playback', title: 'Resume playback on startup', keywords: 'remember position restore' },
		{ tab: 'playback', title: 'Music Videos', keywords: 'video stream mv toggle' },
		{ tab: 'playback', title: 'Filter Explicit Tracks', keywords: 'clean censor' },
		{ tab: 'playback', title: 'Stream Clients & Priority', keywords: 'innertube android ios web' },
		{ tab: 'addons', title: 'Streaming Addons', keywords: 'flac hi-res atmos plugins extensions' },
		{ tab: 'discord', title: 'Discord Rich Presence', keywords: 'rpc activity status' },
		{ tab: 'scrobbling', title: 'Last.fm & ListenBrainz Scrobbling', keywords: 'scrobble history account' },
		{ tab: 'sync', title: 'Nocturne Sync & Device Link', keywords: 'phone remote pair listen together' },
		{ tab: 'performance', title: 'Ultra-Low RAM Usage', keywords: 'ram memory tray unload webview suspend background timers' },
		{ tab: 'performance', title: 'Reduce Motion & Blur', keywords: 'gpu hardware acceleration lag fps' },
		{ tab: 'lyrics', title: 'Lyrics Animation Style', keywords: 'am-lyrics mobile spicy og static' },
		{ tab: 'lyrics', title: 'Lyrics Providers & Priority', keywords: 'limusic lrclib musixmatch unison karaoke mugen' },
		{ tab: 'lyrics', title: 'Hide Chinese Translations', keywords: 'english translation filter' },
		{ tab: 'contributing', title: 'Contribute Lyrics (Powered by Limusic)', keywords: 'contribute sync editor review drafts limusic community' },
		{ tab: 'keybindings', title: 'Keyboard Shortcuts & Global Hotkeys', keywords: 'keys bind media controls' },
		{ tab: 'data', title: 'Caches, Downloads & Storage', keywords: 'clear cache audio disk proxy' },
		{ tab: 'about', title: 'Version & Check for Updates', keywords: 'changelog github release' },
		{ tab: 'about', title: 'App Logs & Diagnostics', keywords: 'logs copy debug crash trace' }
	];

	let appLogsOpen = $state(false);
	let appLogsText = $state('');
	let appLogsPath = $state('');
	let appLogsLoading = $state(false);
	let appLogsCopied = $state(false);

	async function loadAppLogs() {
		appLogsLoading = true;
		try {
			const res = await api.getAppLogs(400);
			appLogsPath = res.path;
			appLogsText = res.content || '(Log file is empty)';
		} catch (e) {
			appLogsText = `Failed to read logs: ${e}`;
		} finally {
			appLogsLoading = false;
		}
	}

	async function toggleAppLogs() {
		appLogsOpen = !appLogsOpen;
		if (appLogsOpen) await loadAppLogs();
	}

	async function copyAppLogs() {
		if (!appLogsText) await loadAppLogs();
		try {
			await navigator.clipboard.writeText(appLogsText);
			appLogsCopied = true;
			setTimeout(() => (appLogsCopied = false), 2000);
		} catch {
			// Fallback ignored if clipboard permission denied
		}
	}

	let settingsSearch = $state('');
	const settingsSearchMatches = $derived.by(() => {
		const q = settingsSearch.trim().toLowerCase();
		if (!q) return [];
		const terms = q.split(/\s+/);
		return SETTINGS_INDEX.filter((entry) => {
			const hay = `${entry.title} ${entry.keywords} ${TABS.find((t) => t.id === entry.tab)?.label ?? ''}`.toLowerCase();
			return terms.every((term) => hay.includes(term));
		});
	});

	// Shared shapes for the settings rows. Kept as strings so the markup below stays readable and
	// every group looks identical without a wrapper component per row.
	const GROUP = 'mb-7 last:mb-1';
	const LABEL =
		'mb-2 px-1 text-[11px] font-semibold uppercase tracking-[0.08em] text-muted-foreground';
	const CARD =
		'divide-y divide-border/60 overflow-hidden rounded-xl border border-border/60 bg-card/80 dark:bg-card/65 backdrop-blur-md shadow-xs';

	const currentTheme = $derived(THEMES.find((t) => t.id === theme.id) ?? THEMES[0]);

	const ACCENTS = [
		'#e11d48',
		'#ea580c',
		'#d97706',
		'#16a34a',
		'#0d9488',
		'#2563eb',
		'#7c3aed',
		'#db2777'
	];
	const SAVED_ACCENTS_KEY = 'nocturne:saved_accents';
	let savedAccents = $state<string[]>(
		(() => {
			if (typeof localStorage === 'undefined') return [];
			try {
				const raw = JSON.parse(localStorage.getItem(SAVED_ACCENTS_KEY) || '[]');
				return Array.isArray(raw) ? raw.filter((v): v is string => typeof v === 'string') : [];
			} catch {
				return [];
			}
		})()
	);

	function saveCurrentAccent() {
		const hex = custom.accent?.trim();
		if (!hex) return;
		if (
			ACCENTS.some((a) => a.toLowerCase() === hex.toLowerCase()) ||
			savedAccents.some((a) => a.toLowerCase() === hex.toLowerCase())
		) {
			return;
		}
		savedAccents = [...savedAccents, hex].slice(-12);
		try {
			localStorage.setItem(SAVED_ACCENTS_KEY, JSON.stringify(savedAccents));
		} catch {}
	}

	function removeSavedAccent(hex: string) {
		savedAccents = savedAccents.filter((a) => a.toLowerCase() !== hex.toLowerCase());
		try {
			localStorage.setItem(SAVED_ACCENTS_KEY, JSON.stringify(savedAccents));
		} catch {}
	}

	const customAccent = $derived(
		custom.accent &&
			!ACCENTS.some((a) => a.toLowerCase() === custom.accent?.toLowerCase()) &&
			!savedAccents.some((a) => a.toLowerCase() === custom.accent?.toLowerCase())
			? custom.accent
			: null
	);

	const isDark = $derived(mode.current === 'dark');
	let hoveredTheme = $state<ThemeId | null>(null);
	let showThemePreview = $state(true);

	const MODES = [
		{ id: 'light', label: 'Light', icon: Sun01Icon },
		{ id: 'dark', label: 'Dark', icon: Moon02Icon },
		{ id: 'system', label: 'System', icon: ComputerIcon }
	] as const;

	const previewHour = new Date().getHours();
	const previewDaypart =
		previewHour < 5
			? 'Good night'
			: previewHour < 12
				? 'Good morning'
				: previewHour < 18
					? 'Good afternoon'
					: 'Good evening';

	const detail = $derived({
		heading: previewDaypart,
		title: playback.now?.title ?? 'Higher Ground',
		artist: playback.now?.artists ?? 'Nova Sky',
		play: 'Play all',
		cover: thumb(playback.now?.thumbnail, 120)
	});

	const live = $derived({
		accent: custom.accent,
		hue: custom.hue,
		radius: custom.radius,
		fontSans: custom.fontSans,
		fontHeading: custom.fontHeading
	});

	interface ThemePreviewStyle {
		bg: string;
		sidebarBg: string;
		cardBg: string;
		accent: string;
		accentFg: string;
		text: string;
		mutedText: string;
		border: string;
		artGradient: string;
	}

	const THEME_PREVIEWS: Record<string, ThemePreviewStyle> = {
		monochrome: {
			bg: '#0f0f12',
			sidebarBg: '#141418',
			cardBg: '#1c1c22',
			accent: '#f4f4f5',
			accentFg: '#09090b',
			text: '#ffffff',
			mutedText: '#71717a',
			border: 'rgba(255,255,255,0.12)',
			artGradient: 'linear-gradient(135deg, #27272a, #52525b)'
		},
		rose: {
			bg: '#0f0c0e',
			sidebarBg: '#161114',
			cardBg: '#21181e',
			accent: '#f43f5e',
			accentFg: '#ffffff',
			text: '#ffffff',
			mutedText: '#9f7b88',
			border: 'rgba(244,63,94,0.25)',
			artGradient: 'linear-gradient(135deg, #e11d48, #fb7185)'
		},
		blue: {
			bg: '#0c0f17',
			sidebarBg: '#101622',
			cardBg: '#172033',
			accent: '#3b82f6',
			accentFg: '#ffffff',
			text: '#ffffff',
			mutedText: '#7d8fa9',
			border: 'rgba(59,130,246,0.25)',
			artGradient: 'linear-gradient(135deg, #2563eb, #60a5fa)'
		},
		lime: {
			bg: '#0d110d',
			sidebarBg: '#131913',
			cardBg: '#1a241a',
			accent: '#84cc16',
			accentFg: '#1a2e05',
			text: '#ffffff',
			mutedText: '#879b7b',
			border: 'rgba(132,204,22,0.25)',
			artGradient: 'linear-gradient(135deg, #65a30d, #a3e635)'
		},
		purple: {
			bg: '#110d18',
			sidebarBg: '#171221',
			cardBg: '#221a31',
			accent: '#a855f7',
			accentFg: '#ffffff',
			text: '#ffffff',
			mutedText: '#9885ab',
			border: 'rgba(168,85,247,0.25)',
			artGradient: 'linear-gradient(135deg, #9333ea, #c084fc)'
		},
		teal: {
			bg: '#0c1314',
			sidebarBg: '#101c1d',
			cardBg: '#16292b',
			accent: '#14b8a6',
			accentFg: '#042f2e',
			text: '#ffffff',
			mutedText: '#7ca2a5',
			border: 'rgba(20,184,166,0.25)',
			artGradient: 'linear-gradient(135deg, #0d9488, #2dd4bf)'
		},
		catppuccin: {
			bg: '#181825',
			sidebarBg: '#11111b',
			cardBg: '#1e1e2e',
			accent: '#cba6f7',
			accentFg: '#11111b',
			text: '#cdd6f4',
			mutedText: '#6c7086',
			border: 'rgba(203,166,247,0.25)',
			artGradient: 'linear-gradient(135deg, #b4befe, #cba6f7)'
		},
		caffeine: {
			bg: '#161210',
			sidebarBg: '#1c1714',
			cardBg: '#29211c',
			accent: '#d97706',
			accentFg: '#ffffff',
			text: '#fef3c7',
			mutedText: '#927d6d',
			border: 'rgba(217,119,6,0.25)',
			artGradient: 'linear-gradient(135deg, #b45309, #f59e0b)'
		},
		neon: {
			bg: '#090714',
			sidebarBg: '#0e0b21',
			cardBg: '#171233',
			accent: '#ec4899',
			accentFg: '#ffffff',
			text: '#fdf4ff',
			mutedText: '#06b6d4',
			border: 'rgba(236,72,153,0.35)',
			artGradient: 'linear-gradient(135deg, #ec4899, #06b6d4)'
		},
		breeze: {
			bg: '#0b1414',
			sidebarBg: '#0f1c1c',
			cardBg: '#152b2b',
			accent: '#10b981',
			accentFg: '#ffffff',
			text: '#e6fffa',
			mutedText: '#6ee7b7',
			border: 'rgba(168,185,129,0.25)',
			artGradient: 'linear-gradient(135deg, #059669, #34d399)'
		},
		glassy: {
			bg: 'rgba(20,25,35,0.85)',
			sidebarBg: 'rgba(30,40,60,0.6)',
			cardBg: 'rgba(255,255,255,0.09)',
			accent: '#38bdf8',
			accentFg: '#082f49',
			text: '#ffffff',
			mutedText: '#94a3b8',
			border: 'rgba(255,255,255,0.25)',
			artGradient: 'linear-gradient(135deg, rgba(56,189,248,0.8), rgba(168,85,247,0.8))'
		},
		native: {
			bg: '#181a1f',
			sidebarBg: '#1f2229',
			cardBg: '#282c34',
			accent: '#4f8cff',
			accentFg: '#ffffff',
			text: '#d7dae0',
			mutedText: '#7e8490',
			border: 'rgba(255,255,255,0.15)',
			artGradient: 'linear-gradient(135deg, #3574d4, #61afef)'
		}
	};

	// --- Themes tab ---
	type FontKey = 'fontSans' | 'fontHeading' | 'fontLyrics';
	const FONT_ROWS: { key: FontKey; label: string; hint: string }[] = [
		{ key: 'fontSans', label: 'Interface font', hint: 'Everything except headings and lyrics.' },
		{ key: 'fontHeading', label: 'Heading font', hint: 'Page and section titles.' },
		{ key: 'fontLyrics', label: 'Lyrics font', hint: 'Synchronized and static lyrics across the player.' }
	];
	let pickerOpen = $state(false);
	// Whether each font row is on "Custom", and the family name typed into it. Kept locally because
	// the select can sit on Custom before anything has been typed.
	let isCustomFont = $state<Record<FontKey, boolean>>({ fontSans: false, fontHeading: false, fontLyrics: false });
	let fontName = $state<Record<FontKey, string>>({ fontSans: '', fontHeading: '', fontLyrics: '' });

	/** Which entry in the font dropdown a resolved stack corresponds to. */
	const fontOptions = $derived([...FONTS, ...fileFonts()]);
	const matchFont = (stack: string) =>
		fontOptions.find((f) => familyName(f.value) === familyName(stack))?.value ?? 'custom';

	async function pickFontFiles() {
		const picked = await open({
			multiple: true,
			title: 'Load a font',
			filters: [{ name: 'Fonts', extensions: ['ttf', 'otf', 'woff', 'woff2'] }]
		});
		for (const path of picked ?? []) {
			try {
				toast.success(`${await addFontFile(path)} loaded — pick it above`);
			} catch (e) {
				toast.error(String(e));
			}
		}
	}

	function chooseFont(key: FontKey, value: string) {
		isCustomFont[key] = value === 'custom';
		if (value === 'custom') fontName[key] = familyName(effective[key]);
		else setCustom({ [key]: value } as Partial<Custom>);
	}

	// Applying a font family rewrites --font-sans/--font-heading on <html>, which restyles and
	// reflows the whole app (and `apply` then re-reads the computed tokens). Doing that per
	// keystroke is what made typing a font name lag (#97), so the input updates immediately and the
	// theme follows once typing pauses. Half-typed names are meaningless anyway.
	const fontTimers: Record<FontKey, ReturnType<typeof setTimeout> | undefined> = {
		fontSans: undefined,
		fontHeading: undefined,
		fontLyrics: undefined
	};

	function typeFont(key: FontKey, name: string) {
		fontName[key] = name;
		clearTimeout(fontTimers[key]);
		fontTimers[key] = setTimeout(() => {
			// Blank clears the override, so the preset's font comes back.
			setCustom({ [key]: name.trim() ? `'${name.trim()}', sans-serif` : null } as Partial<Custom>);
		}, 300);
	}

	let tab = $state<TabId>('general');
	$effect(() => {
		if (ui.settingsFocus) {
			tab =
				ui.settingsFocus === 'limusic'
					? 'contributing'
					: ui.settingsFocus === 'karaoke'
						? 'playback'
						: ui.settingsFocus;
			ui.settingsFocus = null;
		}
	});
	const currentTab = $derived(TABS.find((t) => t.id === tab) ?? TABS[0]);
	let settings = $state<Record<string, string>>({});
	let clients = $state<string[]>([]);
	let clientStats = $state<Record<string, api.ClientStats>>({});
	let proxyInput = $state('');
	let loaded = $state(false);
	let clearing = $state(false);
	let version = $state('');
	getVersion().then((v) => (version = v));
	// Result of the last "Check for updates" click — shown inline (a toast renders behind the modal).
	let updateResult = $state<{ message: string; error: boolean } | null>(null);
	let isMaximized = $state(typeof window !== 'undefined' && localStorage.getItem('settings_maximized') === 'true');

	function toggleMaximize() {
		isMaximized = !isMaximized;
		if (typeof window !== 'undefined') {
			localStorage.setItem('settings_maximized', String(isMaximized));
		}
	}

	// (Re)load whenever the modal opens, so it reflects the current persisted values. Also clear the
	// stale update-check result so re-opening the modal doesn't show it until pressed again.
	// untrack: this reads and writes theme state, and `registerFontFiles` can rewrite it again when
	// it prunes a deleted font. Opening the modal is the only thing that should run it.
	$effect(() => {
		if (!ui.settingsOpen) return;
		untrack(() => {
			load();
			updateResult = null;
			pickerOpen = false;
			readBack();
			// Catches a font deleted while the app was running, not just between launches.
			registerFontFiles();
			for (const key of ['fontSans', 'fontHeading', 'fontLyrics'] as FontKey[]) {
				isCustomFont[key] = matchFont(effective[key]) === 'custom';
				fontName[key] = isCustomFont[key] ? familyName(effective[key]) : '';
			}
		});
	});

	async function checkUpdates() {
		updateResult = await checkForUpdatesInteractive();
	}

	let lastfmConnected = $state(false);
	let lastfmUser = $state<string | null>(null);
	let lastfmConnecting = $state(false);

	async function loadLastfm() {
		try {
			const s = await api.lastfmStatus();
			lastfmConnected = s.connected;
			lastfmUser = s.username ?? null;
		} catch {}
	}

	async function connectLastfm() {
		lastfmConnecting = true;
		try {
			await api.lastfmConnect();
			toast('Approve Nocturne in your browser');
		} catch (e) {
			lastfmConnecting = false;
			toast.error(String(e));
		}
	}

	async function disconnectLastfm() {
		try {
			await api.lastfmDisconnect();
			lastfmConnected = false;
			lastfmUser = null;
			toast.success('Last.fm disconnected');
		} catch (e) {
			toast.error(String(e));
		}
	}

	onMount(() => {
		// Without this syncInfo stays null and the pairing PIN row cannot show the server's PIN.
		void api.linkState().then(applyLinkState).catch(() => {});
		const sub = api.onLastfmState((s) => {
			lastfmConnecting = false;
			lastfmConnected = s.connected;
			lastfmUser = s.username ?? null;
		});
		return () => {
			sub.then((u) => u());
		};
	});

	// --- Keybindings tab ---
	let recordingAction = $state<ShortcutAction | null>(null);

	function startRecording(action: ShortcutAction) {
		recordingAction = action;
	}

	function stopRecording() {
		recordingAction = null;
	}

	function onKeyRecord(e: KeyboardEvent) {
		if (!recordingAction) return;
		e.preventDefault();
		e.stopPropagation();

		if (e.key === 'Escape') {
			stopRecording();
			return;
		}

		const combo = normalizeEvent(e);
		if (combo) {
			const targetAction = recordingAction;
			setKeybinding(targetAction, combo);
			const def = SHORTCUT_DEFINITIONS.find((d) => d.id === targetAction);
			toast.success(`Updated shortcut for ${def?.label ?? targetAction}`);
			stopRecording();
		}
	}

	async function load() {
		try {
			const [s, c, stats] = await Promise.all([
				api.getSettings(),
				api.getStreamClients(),
				api.getClientLatencies().catch(() => []),
				loadLastfm()
			]);
			settings = s;
			let clientOrder = c;
			if (s.stream_client_priority) {
				try {
					const parsed = JSON.parse(s.stream_client_priority);
					if (Array.isArray(parsed) && parsed.length) {
						const set = new Set(parsed);
						clientOrder = [...parsed, ...c.filter((x) => !set.has(x))];
					}
				} catch {}
			}
			clients = clientOrder;
			autoRankClients = s.stream_client_auto_rank !== 'false';
			const smap: Record<string, api.ClientStats> = {};
			for (const st of stats as api.ClientStats[]) {
				smap[st.key] = st;
			}
			clientStats = smap;
			proxyInput = s.proxy ?? '';
			initLyricsProviders(s.lyrics_providers ?? s.lyrics_priority);
			eqEnabled = s.equalizer_enabled === 'true';
			eqPreamp = parseFloat(s.equalizer_preamp || '0') || 0;
			eqPreset = s.equalizer_preset || 'Flat';
			if (s.equalizer_bands) {
				try {
					const parsed = JSON.parse(s.equalizer_bands);
					if (Array.isArray(parsed) && parsed.length === EQ_FREQUENCIES.length) {
						eqBands = parsed;
					} else {
						eqBands = EQ_FREQUENCIES.map((freq) => ({ freq, gain: 0, q: 1.4 }));
					}
				} catch {
					eqBands = EQ_FREQUENCIES.map((freq) => ({ freq, gain: 0, q: 1.4 }));
				}
			} else {
				eqBands = EQ_FREQUENCIES.map((freq) => ({ freq, gain: 0, q: 1.4 }));
			}
			await Promise.all([loadCustomProviders(), loadCacheStats(), loadCommunityAddons()]);
		} catch (e) {
			toast.error(String(e));
		}
		loaded = true;
	}

	// Custom lyric providers state
	let customProviders = $state<api.CustomLyricProvider[]>([]);
	let newCustomName = $state('');
	let newCustomUrl = $state('');
	let newCustomFormat = $state<'lrclib' | 'ttml' | 'lrc' | 'json'>('lrclib');
	let showAddCustom = $state(false);

	async function loadCustomProviders() {
		try {
			customProviders = await api.getCustomLyricProviders();
		} catch (e) {
			console.error('Failed to load custom lyric providers', e);
		}
	}

	async function addCustomProvider() {
		if (!newCustomName.trim() || !newCustomUrl.trim()) {
			toast.error('Provider name and URL are required');
			return;
		}
		const id = 'custom_' + Date.now();
		const updated = [
			...customProviders,
			{
				id,
				name: newCustomName.trim(),
				url: newCustomUrl.trim(),
				format: newCustomFormat,
				enabled: true
			}
		];
		try {
			await api.saveCustomLyricProviders(updated);
			customProviders = updated;
			newCustomName = '';
			newCustomUrl = '';
			showAddCustom = false;
			toast.success('Custom lyric provider added');
		} catch (e) {
			toast.error(String(e));
		}
	}

	async function toggleCustomProvider(id: string, on: boolean) {
		const updated = customProviders.map((p) => (p.id === id ? { ...p, enabled: on } : p));
		try {
			await api.saveCustomLyricProviders(updated);
			customProviders = updated;
		} catch (e) {
			toast.error(String(e));
		}
	}

	async function removeCustomProvider(id: string) {
		const updated = customProviders.filter((p) => p.id !== id);
		try {
			await api.saveCustomLyricProviders(updated);
			customProviders = updated;
			toast.success('Custom lyric provider removed');
		} catch (e) {
			toast.error(String(e));
		}
	}

	// Cache stats & limit state
	let cacheStats = $state<api.CacheStats | null>(null);
	let cacheLimitMb = $state<number | null>(null);

	function formatBytes(bytes: number): string {
		if (!bytes || bytes === 0) return '0 B';
		const k = 1024;
		const sizes = ['B', 'KB', 'MB', 'GB'];
		const i = Math.floor(Math.log(bytes) / Math.log(k));
		return parseFloat((bytes / Math.pow(k, i)).toFixed(1)) + ' ' + sizes[i];
	}

	async function loadCacheStats() {
		try {
			const stats = await api.getCacheStats();
			cacheStats = stats;
			cacheLimitMb = stats.limit_mb;
		} catch (e) {
			console.error('Failed to load cache stats', e);
		}
	}

	async function updateCacheLimit(mb: number | null) {
		cacheLimitMb = mb;
		try {
			await api.setCacheLimit(mb);
			toast.success(
				mb
					? `Cache limit set to ${mb >= 1024 ? mb / 1024 + ' GB' : mb + ' MB'}`
					: 'Cache limit set to Unlimited'
			);
			await loadCacheStats();
		} catch (e) {
			toast.error(String(e));
		}
	}

	async function clearCacheKind(which: 'audio' | 'cipher' | 'covers' | 'all') {
		clearing = true;
		try {
			await api.clearCacheData(which);
			toast.success(`${which === 'all' ? 'All caches' : which + ' cache'} cleared`);
			await loadCacheStats();
		} catch (e) {
			toast.error(String(e));
		} finally {
			clearing = false;
		}
	}

	interface LyricsProviderInfo {
		id: string;
		name: string;
		description: string;
		badge?: string;
		enabled: boolean;
	}

	const ALL_PROVIDERS: Omit<LyricsProviderInfo, 'enabled'>[] = [
		{
			id: 'limusic',
			name: 'Limusic',
			description: 'Community-synced word-by-word lyrics.',
			badge: 'Community'
		},
		{
			id: 'betterlyrics',
			name: 'Better Lyrics',
			description: 'High-precision syllable-by-syllable & word-level synchronized lyrics (TTML/eLRC).',
			badge: 'Word Sync'
		},
		{
			id: 'amll',
			name: 'AMLL TTML DB',
			description: 'Community-curated TTML lyrics with precise word and syllable timing.',
			badge: 'TTML Word Sync'
		},
		{
			id: 'karaokemugen',
			name: 'Karaoke Mugen / kara.moe',
			description: 'Community karaoke lyrics with precise syllable timing and strong anime/game coverage.',
			badge: 'Syllable Sync'
		},
		{
			id: 'lrclib',
			name: 'LRCLIB',
			description: 'Open community database of synchronized and plain lyrics with wide global coverage.',
			badge: 'Line Sync'
		},
		{
			id: 'ytm',
			name: 'YouTube Music',
			description: 'Official real-time timed lyrics extracted directly from YouTube Music.',
			badge: 'Official'
		},
		{
			id: 'qq',
			name: 'QQ Music',
			description: 'Synchronized lyrics database with extensive Asian and international catalogue coverage.',
			badge: 'LRC'
		},
		{
			id: 'kugou',
			name: 'Kugou',
			description: 'High-coverage LRC lyrics archive matched by exact audio duration.',
			badge: 'LRC'
		},
		{
			id: 'youlyplus',
			name: 'YouLyPlus',
			description: 'High-accuracy synchronized lyrics with word-level annotations and community sync.',
			badge: 'Enhanced'
		},
		{
			id: 'unison',
			name: 'Unison',
			description: "Unison's curated TTML/LRC database with rich, line-synced, and plain lyrics.",
			badge: 'Rich Sync'
		},
		{
			id: 'paxsenix',
			name: 'Paxsenix',
			description: 'Aggregated synchronized and romanized lyrics provider covering broad streaming catalogues.',
			badge: 'Universal'
		}
	];

	let lyricsProviders = $state<LyricsProviderInfo[]>([]);

	function initLyricsProviders(saved?: string) {
		const defaultIds = [
			'limusic',
			'betterlyrics',
			'amll',
			'karaokemugen',
			'lrclib',
			'ytm',
			'qq',
			'kugou',
			'youlyplus',
			'unison',
			'paxsenix'
		];
		let enabledIds: string[] = defaultIds;
		let savedOrder: string[] = [];
		if (saved && saved.trim()) {
			try {
				if (saved.trim().startsWith('[')) {
					savedOrder = JSON.parse(saved);
				} else {
					savedOrder = saved.split(',').map((s) => s.trim().toLowerCase()).filter(Boolean);
				}
			} catch {}
		}
		if (savedOrder.length > 0) {
			enabledIds = savedOrder;
		}

		const map = new Map(ALL_PROVIDERS.map((p) => [p.id, p]));
		const result: LyricsProviderInfo[] = [];

		for (const id of enabledIds) {
			const item = map.get(id);
			if (item) {
				result.push({ ...item, enabled: true });
				map.delete(id);
			}
		}
		for (const item of map.values()) {
			result.push({ ...item, enabled: false });
		}
		lyricsProviders = result;
	}

	async function saveLyricsProviders() {
		const enabledIds = lyricsProviders.filter((p) => p.enabled).map((p) => p.id);
		const value = enabledIds.join(',');
		settings.lyrics_providers = value;
		await api.setSetting('lyrics_providers', value);
		toast.success('Lyrics priority updated');
	}

	function moveProvider(index: number, direction: -1 | 1) {
		const target = index + direction;
		if (target < 0 || target >= lyricsProviders.length) return;
		const item = lyricsProviders[index];
		lyricsProviders.splice(index, 1);
		lyricsProviders.splice(target, 0, item);
		saveLyricsProviders();
	}

	function toggleProvider(id: string, on: boolean) {
		const p = lyricsProviders.find((x) => x.id === id);
		if (p) {
			p.enabled = on;
			saveLyricsProviders();
		}
	}

	function resetLyricsProviders() {
		initLyricsProviders();
		saveLyricsProviders();
	}

	const quality = $derived(settings.quality === 'VERY_HIGH' ? 'LOSSLESS' : (settings.quality ?? 'HIGH'));
	const downloadQuality = $derived(
		settings.download_quality && ['LOSSLESS', 'HI_RES_LOSSLESS', 'DOLBY_ATMOS', 'VERY_HIGH'].includes(settings.download_quality)
			? 'HIGH'
			: (settings.download_quality ?? (['LOW'].includes(prefs.downloadQuality) ? prefs.downloadQuality : 'HIGH'))
	);
	const downloadAskOn = $derived(prefs.downloadAlwaysAsk);
	const historyOn = $derived(settings.enable_history !== 'false');
	const autoplayOn = $derived(settings.autoplay !== 'false');
	const resumePlaybackOnStartupOn = $derived(settings.resume_playback_on_startup === 'true');
	const hideVideosOn = $derived(settings.hide_videos === 'true');
	// Off until the setting is turned on: still experimental, so nobody gets video they didn't ask
	// for. Same test in `player.svelte.ts`, which hydrates `prefs` at launch.
	const musicVideosOn = $derived(settings.music_videos === 'true');
	const boiduOn = $derived(settings.lyrics_boidu !== 'false');
	const filterExplicitOn = $derived(settings.filter_explicit === 'true');
	const animatedArtworkOn = $derived(settings.animated_artwork !== 'false');
	const preventDuplicatesOn = $derived(settings.prevent_duplicates === 'true');
	const autoPauseOn = $derived(settings.auto_pause_other_audio === 'true');
	const updateBannerOn = $derived(settings.update_banner !== 'false');
	const crossfadeSecs = $derived(parseInt(settings.crossfade_seconds || '0', 10) || 0);
	const automixOn = $derived(settings.automix === 'true');
	const normalizeOn = $derived(settings.normalize_volume !== 'false');
	const bitPerfectOn = $derived(settings.bit_perfect === 'true');
	const directAddonStreamingOn = $derived(settings.direct_addon_streaming === 'true');

	async function setNormalize(on: boolean) {
		settings.normalize_volume = on ? 'true' : 'false';
		await api.setSetting('normalize_volume', settings.normalize_volume);
	}

	async function setBitPerfect(on: boolean) {
		settings.bit_perfect = on ? 'true' : 'false';
		await api.setSetting('bit_perfect', settings.bit_perfect);
		toast.success(
			on
				? 'Bit-Perfect Exclusive Mode enabled (EQ, FX & software volume bypassed)'
				: 'Bit-Perfect Exclusive Mode disabled'
		);
	}

	async function setDirectAddonStreaming(on: boolean) {
		settings.direct_addon_streaming = on ? 'true' : 'false';
		await api.setSetting('direct_addon_streaming', settings.direct_addon_streaming);
		await api.clearCaches();
		toast.success(
			on
				? 'Direct addon streaming enabled'
				: 'Opus-first with background HQ upgrade enabled'
		);
	}

	async function setCrossfade(secs: number) {
		settings.crossfade_seconds = secs.toString();
		await api.setSetting('crossfade_seconds', secs.toString());
	}

	async function setAutomix(on: boolean) {
		settings.automix = on ? 'true' : 'false';
		await api.setSetting('automix', settings.automix);
	}

	// --- Equalizer state ---
	const EQ_FREQUENCIES = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
	const EQ_LABELS = ['32Hz', '64Hz', '125Hz', '250Hz', '500Hz', '1kHz', '2kHz', '4kHz', '8kHz', '16kHz'];

	interface EqPreset {
		name: string;
		preamp: number;
		gains: number[];
	}

	const EQ_PRESETS: EqPreset[] = [
		{ name: 'Flat', preamp: 0, gains: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0] },
		{ name: 'Bass Boost', preamp: -2, gains: [5.0, 4.5, 3.5, 2.0, 0.5, 0, 0, 0, 0, 0] },
		{ name: 'Bass Reducer', preamp: 0, gains: [-5.0, -4.0, -3.0, -1.5, 0, 0, 0, 0, 0, 0] },
		{ name: 'Treble Boost', preamp: -2, gains: [0, 0, 0, 0, 0, 0.5, 2.0, 3.5, 4.5, 5.0] },
		{ name: 'Treble Reducer', preamp: 0, gains: [0, 0, 0, 0, 0, -0.5, -2.0, -3.0, -4.0, -5.0] },
		{ name: 'Vocal Boost', preamp: -1.5, gains: [-2.0, -1.5, 0, 1.5, 3.0, 3.5, 3.0, 1.5, 0, -1.0] },
		{ name: 'Electronic', preamp: -2, gains: [4.5, 4.0, 2.0, 0, -1.5, 1.5, 0, 1.0, 3.5, 4.0] },
		{ name: 'Rock', preamp: -2, gains: [4.5, 3.0, 1.5, 0, -1.0, -0.5, 1.5, 3.0, 3.5, 4.0] },
		{ name: 'Classical', preamp: -1.5, gains: [3.5, 3.0, 2.5, 1.5, -1.0, -1.0, 0, 2.0, 3.0, 3.5] },
		{ name: 'Pop', preamp: -2, gains: [-1.5, 1.5, 3.5, 4.0, 3.0, 0, -1.0, -1.0, 1.5, 2.0] },
		{ name: 'Acoustic', preamp: -1.5, gains: [3.5, 3.0, 1.5, 1.0, 1.5, 1.5, 2.0, 3.0, 2.5, 2.0] },
		{ name: 'Hip Hop', preamp: -2.5, gains: [5.5, 4.5, 2.5, 1.0, -0.5, 1.5, -1.0, 1.0, 2.0, 3.0] }
	];

	let eqEnabled = $state(false);
	let eqPreamp = $state(0);
	let eqPreset = $state('Flat');
	let eqBands = $state<api.EqBand[]>(
		EQ_FREQUENCIES.map((freq) => ({ freq, gain: 0, q: 1.4 }))
	);

	const eqCurvePath = $derived.by(() => {
		const points: { x: number; y: number }[] = [];
		const w = 400;
		const h = 80;
		const midY = 40;
		const scaleY = 30 / 12;

		for (let i = 0; i < eqBands.length; i++) {
			const x = 20 + i * 40;
			const gain = eqBands[i]?.gain ?? 0;
			const y = Math.max(8, Math.min(72, midY - gain * scaleY));
			points.push({ x, y });
		}

		if (points.length === 0) return { line: '', area: '', points: [] };

		const allPts = [{ x: 0, y: points[0].y }, ...points, { x: w, y: points[points.length - 1].y }];

		let linePath = `M ${allPts[0].x} ${allPts[0].y}`;
		for (let i = 0; i < allPts.length - 1; i++) {
			const p0 = allPts[Math.max(0, i - 1)];
			const p1 = allPts[i];
			const p2 = allPts[i + 1];
			const p3 = allPts[Math.min(allPts.length - 1, i + 2)];

			const cp1x = p1.x + (p2.x - p0.x) / 6;
			const cp1y = p1.y + (p2.y - p0.y) / 6;
			const cp2x = p2.x - (p3.x - p1.x) / 6;
			const cp2y = p2.y - (p3.y - p1.y) / 6;

			linePath += ` C ${cp1x.toFixed(1)} ${cp1y.toFixed(1)}, ${cp2x.toFixed(1)} ${cp2y.toFixed(1)}, ${p2.x.toFixed(1)} ${p2.y.toFixed(1)}`;
		}

		const areaPath = `${linePath} L ${w} ${h} L 0 ${h} Z`;
		return { line: linePath, area: areaPath, points };
	});

	let eqDebounceTimer: ReturnType<typeof setTimeout> | null = null;
	function triggerApplyEqualizer(debounceMs = 50) {
		if (eqDebounceTimer) clearTimeout(eqDebounceTimer);
		if (debounceMs <= 0) {
			applyEqualizer();
		} else {
			eqDebounceTimer = setTimeout(() => {
				applyEqualizer();
			}, debounceMs);
		}
	}

	async function applyEqualizer() {
		try {
			const bandsCopy = $state.snapshot(eqBands);
			settings.equalizer_enabled = eqEnabled ? 'true' : 'false';
			settings.equalizer_preamp = eqPreamp.toString();
			settings.equalizer_bands = JSON.stringify(bandsCopy);
			settings.equalizer_preset = eqPreset;
			await api.setEqualizer(eqEnabled, eqPreamp, bandsCopy);
			await api.setSetting('equalizer_preset', eqPreset);
		} catch (e) {
			console.error('Failed to update equalizer:', e);
		}
	}

	function setEqBandGain(index: number, gain: number) {
		if (index < 0 || index >= eqBands.length) return;
		eqBands[index].gain = Math.round(gain * 10) / 10;
		eqPreset = 'Custom';
		triggerApplyEqualizer(50);
	}

	function setEqPreamp(preamp: number) {
		eqPreamp = Math.round(preamp * 10) / 10;
		triggerApplyEqualizer(50);
	}

	function toggleEqualizer(enabled: boolean) {
		eqEnabled = enabled;
		triggerApplyEqualizer(0);
	}

	function selectEqPreset(presetName: string) {
		const p = EQ_PRESETS.find((x) => x.name === presetName);
		if (!p) return;
		eqPreset = p.name;
		eqPreamp = p.preamp;
		eqBands = EQ_FREQUENCIES.map((freq, i) => ({
			freq,
			gain: p.gains[i] ?? 0,
			q: 1.4
		}));
		triggerApplyEqualizer(0);
	}

	function resetEqualizer() {
		selectEqPreset('Flat');
	}

	const trayOn = $derived(settings.close_to_tray !== 'false');
	const autostartOn = $derived(settings.autostart === 'true');
	const disabled = $derived(
		new Set(
			(settings.disabled_stream_clients ?? '')
				.split(',')
				.map((s) => s.trim())
				.filter(Boolean)
		)
	);

	let communityAddonsEnabled = $state(false);
	let communityAddons = $state<api.CommunityAddon[]>([]);
	let showAddAddon = $state(false);
	let newAddonUrl = $state('');
	let addingAddon = $state(false);
	let verifyingAddonId = $state<string | null>(null);
	let verifyingAll = $state(false);
	let addonVerifyResults = $state<Record<string, { ok: boolean; message: string }>>({});
	let verifyAllSummary = $state<{ ok: boolean; text: string } | null>(null);

	async function loadCommunityAddons() {
		try {
			const [enabled, addons] = await Promise.all([
				api.getCommunityAddonsEnabled(),
				api.getCommunityAddons()
			]);
			communityAddonsEnabled = enabled;
			communityAddons = addons;
		} catch (e) {
			console.error('Failed to load community addons', e);
		}
	}

	async function toggleCommunityAddonsEnabled(on: boolean) {
		communityAddonsEnabled = on;
		try {
			await api.setCommunityAddonsEnabled(on);
			toast.success(on ? 'Community addons enabled' : 'Community addons disabled');
		} catch (e) {
			toast.error(String(e));
		}
	}

	async function handleAddAddon() {
		if (!newAddonUrl.trim()) {
			toast.error('Addon manifest or server URL is required');
			return;
		}
		addingAddon = true;
		try {
			const added = await api.addCommunityAddon(newAddonUrl.trim());
			communityAddons = await api.getCommunityAddons();
			newAddonUrl = '';
			showAddAddon = false;
			toast.success(`Added addon: ${added.name}`);
		} catch (e) {
			toast.error(`Failed to add addon: ${e}`);
		} finally {
			addingAddon = false;
		}
	}

	async function handleReverifyAddon(id: string) {
		verifyingAddonId = id;
		verifyAllSummary = null;
		try {
			const updated = await api.reverifyCommunityAddon(id);
			communityAddons = await api.getCommunityAddons();
			addonVerifyResults = {
				...addonVerifyResults,
				[id]: { ok: true, message: 'Online' }
			};
			toast.success(`Addon "${updated.name}" re-verified (Online)`);
		} catch (e) {
			const msg = String(e).replace(/^Error:\s*/, '').trim() || 'Unreachable';
			addonVerifyResults = {
				...addonVerifyResults,
				[id]: { ok: false, message: msg }
			};
			toast.error(`Verification failed: ${e}`);
		} finally {
			verifyingAddonId = null;
		}
	}

	async function handleReverifyAllAddons() {
		if (communityAddons.length === 0) return;
		verifyingAll = true;
		verifyAllSummary = null;
		let successCount = 0;
		let failCount = 0;
		const nextResults: Record<string, { ok: boolean; message: string }> = {
			...addonVerifyResults
		};
		for (const addon of communityAddons) {
			try {
				await api.reverifyCommunityAddon(addon.id);
				nextResults[addon.id] = { ok: true, message: 'Online' };
				successCount++;
			} catch (e) {
				const msg = String(e).replace(/^Error:\s*/, '').trim() || 'Unreachable';
				nextResults[addon.id] = { ok: false, message: msg };
				failCount++;
			}
		}
		addonVerifyResults = nextResults;
		communityAddons = await api.getCommunityAddons();
		verifyingAll = false;
		verifyAllSummary = {
			ok: failCount === 0,
			text:
				failCount === 0
					? `${successCount}/${successCount} Online`
					: `${successCount} Online, ${failCount} Failed`
		};
		if (failCount === 0) {
			toast.success(`All ${successCount} addon(s) verified successfully`);
		} else {
			toast(`${successCount} verified, ${failCount} unreachable or failed verification`);
		}
	}

	async function handleToggleAddon(id: string, on: boolean) {
		try {
			await api.toggleCommunityAddon(id, on);
			communityAddons = await api.getCommunityAddons();
		} catch (e) {
			toast.error(String(e));
		}
	}

	async function handleRemoveAddon(id: string) {
		try {
			await api.removeCommunityAddon(id);
			communityAddons = await api.getCommunityAddons();
			toast.success('Addon removed');
		} catch (e) {
			toast.error(String(e));
		}
	}

	const QUALITIES = [
		{ id: 'MAX', label: 'Max Audio Quality (Opus → Hi-Res / Atmos)' },
		{ id: 'DOLBY_ATMOS', label: 'Dolby Atmos' },
		{ id: 'HI_RES_LOSSLESS', label: 'Hi-Res Lossless (24-bit / up to 192 kHz)' },
		{ id: 'LOSSLESS', label: 'Lossless (16-bit / 44.1 kHz)' },
		{ id: 'HIGH', label: 'High (256 kbps AAC / 160 kbps Opus)' },
		{ id: 'AUTO', label: 'Auto (Adaptive)' },
		{ id: 'LOW', label: 'Low (64 kbps)' }
	];

	const DOWNLOAD_QUALITIES = [
		{ id: 'HIGH', label: 'High (256 kbps AAC / 160 kbps Opus)' },
		{ id: 'LOW', label: 'Low (64 kbps)' }
	];

	async function setQuality(q: string) {
		settings.quality = q;
		if (q === 'DOLBY_ATMOS') {
			settings.dolby_atmos = 'true';
			setDolbyAtmos(true);
			await api.setSetting('dolby_atmos', 'true');
		} else if (q === 'HI_RES_LOSSLESS') {
			// If Hi-Res is selected, don't think about Dolby at all
			settings.dolby_atmos = 'false';
			setDolbyAtmos(false);
			await api.setSetting('dolby_atmos', 'false');
		}
		await api.setSetting('quality', q);
		// Cached URLs are keyed by video only, so clear them to apply the new quality everywhere.
		await api.clearCaches();
		toast.success('Audio quality updated');
	}

	async function setDolbyAtmosSetting(on: boolean) {
		settings.dolby_atmos = on ? 'true' : 'false';
		setDolbyAtmos(on);
		if (on && settings.quality !== 'HI_RES_LOSSLESS' && settings.quality !== 'MAX') {
			settings.quality = 'DOLBY_ATMOS';
			await api.setSetting('quality', 'DOLBY_ATMOS');
		} else if (!on && settings.quality === 'DOLBY_ATMOS') {
			settings.quality = 'LOSSLESS';
			await api.setSetting('quality', 'LOSSLESS');
		}
		await api.setSetting('dolby_atmos', settings.dolby_atmos);
		await api.clearCaches();
		toast.success(on ? 'Dolby Atmos prioritized' : 'Dolby Atmos disabled');
	}

	async function setDownloadQuality(q: string) {
		const clamped = ['MAX', 'LOSSLESS', 'HI_RES_LOSSLESS', 'DOLBY_ATMOS', 'VERY_HIGH'].includes(q.toUpperCase()) ? 'HIGH' : q;
		settings.download_quality = clamped;
		prefs.downloadQuality = clamped;
		if (typeof window !== 'undefined') localStorage.setItem('download_quality', clamped);
		await api.setSetting('download_quality', clamped);
		toast.success('Download audio quality updated');
	}

	async function setDownloadAlwaysAsk(on: boolean) {
		prefs.downloadAlwaysAsk = on;
		if (typeof window !== 'undefined') localStorage.setItem('download_always_ask', on ? 'true' : 'false');
		await api.setSetting('download_always_ask', on ? 'true' : 'false');
	}

	async function setHistory(on: boolean) {
		settings.enable_history = on ? 'true' : 'false';
		await api.setSetting('enable_history', settings.enable_history);
	}

	async function setAutoplay(on: boolean) {
		settings.autoplay = on ? 'true' : 'false';
		await api.setSetting('autoplay', settings.autoplay);
	}

	async function setResumePlaybackOnStartup(on: boolean) {
		settings.resume_playback_on_startup = on ? 'true' : 'false';
		await api.setSetting('resume_playback_on_startup', settings.resume_playback_on_startup);
	}

	async function setFilterExplicit(on: boolean) {
		settings.filter_explicit = on ? 'true' : 'false';
		prefs.filterExplicit = on;
		await api.setSetting('filter_explicit', settings.filter_explicit);
	}

	async function setAnimatedArtwork(on: boolean) {
		settings.animated_artwork = on ? 'true' : 'false';
		prefs.animatedArtwork = on;
		await api.setSetting('animated_artwork', settings.animated_artwork);
	}

	// Also lands in `prefs`, which is where the player view reads it: the switch has to take effect
	// on the track that's already playing, not on the next launch.
	async function setMusicVideos(on: boolean) {
		settings.music_videos = on ? 'true' : 'false';
		prefs.musicVideos = on;
		await api.setSetting('music_videos', settings.music_videos);
	}

	async function setHideVideos(on: boolean) {
		settings.hide_videos = on ? 'true' : 'false';
		await api.setSetting('hide_videos', settings.hide_videos);
	}

	async function setBoidu(on: boolean) {
		settings.lyrics_boidu = on ? 'true' : 'false';
		await api.setSetting('lyrics_boidu', settings.lyrics_boidu);
	}

	async function setPreventDuplicates(on: boolean) {
		settings.prevent_duplicates = on ? 'true' : 'false';
		await api.setSetting('prevent_duplicates', settings.prevent_duplicates);
	}

	async function setAutoPause(on: boolean) {
		settings.auto_pause_other_audio = on ? 'true' : 'false';
		await api.setSetting('auto_pause_other_audio', settings.auto_pause_other_audio);
	}

	async function setUpdateBanner(on: boolean) {
		settings.update_banner = on ? 'true' : 'false';
		await api.setSetting('update_banner', settings.update_banner);
	}

	async function setTray(on: boolean) {
		settings.close_to_tray = on ? 'true' : 'false';
		await api.setSetting('close_to_tray', settings.close_to_tray);
	}

	async function setAutostart(on: boolean) {
		settings.autostart = on ? 'true' : 'false';
		try {
			await api.setSetting('autostart', settings.autostart);
		} catch (e) {
			settings.autostart = on ? 'false' : 'true'; // registration failed — revert the switch
			toast.error(String(e));
		}
	}

	const startMinimizedOn = $derived(settings.start_minimized === 'true');
	async function setStartMinimized(on: boolean) {
		settings.start_minimized = on ? 'true' : 'false';
		await api.setSetting('start_minimized', settings.start_minimized);
	}

	const trackNotificationsOn = $derived(settings.track_notifications === 'true');
	async function setTrackNotifications(on: boolean) {
		settings.track_notifications = on ? 'true' : 'false';
		await api.setSetting('track_notifications', settings.track_notifications);
	}

	let ramDetailsOpen = $state(false);
	let experimentalWebviewRam = $state(false);
	$effect(() => {
		if (ui.settingsOpen) {
			api.getWebviewRamFlags()
				.then((on) => (experimentalWebviewRam = on))
				.catch(() => {});
		}
	});
	const ramUnloadTrayMode = $derived(
		(settings.ram_unload_tray_mode as 'off' | 'balanced' | 'ultra' | undefined) ?? 'off'
	);
	const ramWebviewSuspendOn = $derived(settings.ram_webview_suspend === 'true');
	const ramDestroyTrayOn = $derived(settings.ram_destroy_tray === 'true');
	const ramPauseBgUiOn = $derived(settings.ram_pause_bg_ui === 'true');
	const ramSaverMasterOn = $derived(
		ramUnloadTrayMode !== 'off' || ramWebviewSuspendOn || ramPauseBgUiOn
	);

	async function setRamSaverMaster(on: boolean) {
		const nextUnload = on ? (ramUnloadTrayMode === 'off' ? 'balanced' : ramUnloadTrayMode) : 'off';
		const nextBool = on ? 'true' : 'false';
		settings.ram_saver_master = nextBool;
		settings.ram_unload_tray_mode = nextUnload;
		settings.ram_webview_suspend = nextBool;
		settings.ram_pause_bg_ui = nextBool;
		localStorage.setItem('nocturne_ram_pause_bg_ui', nextBool);
		await Promise.all([
			api.setSetting('ram_saver_master', nextBool),
			api.setSetting('ram_unload_tray_mode', nextUnload),
			api.setSetting('ram_webview_suspend', nextBool),
			api.setSetting('ram_pause_bg_ui', nextBool)
		]);
	}

	async function setRamUnloadTrayMode(mode: 'off' | 'balanced' | 'ultra') {
		settings.ram_unload_tray_mode = mode;
		await api.setSetting('ram_unload_tray_mode', mode);
	}

	async function setRamWebviewSuspend(on: boolean) {
		const val = on ? 'true' : 'false';
		settings.ram_webview_suspend = val;
		await api.setSetting('ram_webview_suspend', val);
	}

	async function setRamDestroyTray(on: boolean) {
		const val = on ? 'true' : 'false';
		settings.ram_destroy_tray = val;
		await api.setSetting('ram_destroy_tray', val);
	}

	async function setRamPauseBgUi(on: boolean) {
		const val = on ? 'true' : 'false';
		settings.ram_pause_bg_ui = val;
		localStorage.setItem('nocturne_ram_pause_bg_ui', val);
		await api.setSetting('ram_pause_bg_ui', val);
	}

	let pairQrDataUrl = $state<string | null>(null);
	let pairCodeCopied = $state(false);
	let pairCodeCopiedTimer: ReturnType<typeof setTimeout> | null = null;
	let joinLinkCode = $state('');
	let joiningLink = $state(false);

	async function joinExistingDeviceLink() {
		const cleaned = joinLinkCode.replace(/[^a-zA-Z0-9]/g, '').toUpperCase();
		if (cleaned.length !== 6) {
			toast.error('Enter a 6-character pairing code');
			return;
		}
		joiningLink = true;
		try {
			await api.linkClaim(cleaned);
			joinLinkCode = '';
			toast.success('Joined existing Play Anywhere group');
		} catch (e) {
			toast.error(String(e));
		} finally {
			joiningLink = false;
		}
	}

	$effect(() => {
		const code = link.pairing?.code;
		if (!code) {
			pairQrDataUrl = null;
			return;
		}
		void QRCode.toDataURL(`nocturne://link?code=${code}`, { margin: 1, width: 140 })
			.then((url) => {
				if (link.pairing?.code === code) pairQrDataUrl = url;
			})
			.catch(() => {
				pairQrDataUrl = null;
			});
	});

	async function startDeviceLinkPairing() {
		try {
			await api.linkStartPairing();
		} catch (e) {
			toast.error(String(e));
		}
	}

	async function copyPairCode(code: string) {
		try {
			await navigator.clipboard.writeText(code);
			pairCodeCopied = true;
			if (pairCodeCopiedTimer) clearTimeout(pairCodeCopiedTimer);
			pairCodeCopiedTimer = setTimeout(() => {
				pairCodeCopied = false;
			}, 2000);
			toast.success('Pairing code copied');
		} catch {
			toast.info(code);
		}
	}

	async function unlinkPeer(id: string) {
		try {
			await api.linkUnlink(id);
			toast.success('Device unlinked');
		} catch (e) {
			toast.error(String(e));
		}
	}

	async function forgetDeviceLink() {
		try {
			await api.linkForget();
			toast('Unlinked this desktop');
		} catch (e) {
			toast.error(String(e));
		}
	}

	let autoRankClients = $state(true);
	let benchmarkingClients = $state(false);

	async function runClientBenchmark() {
		benchmarkingClients = true;
		try {
			const stats = await api.benchmarkStreamClients();
			const smap: Record<string, api.ClientStats> = {};
			for (const st of stats) {
				smap[st.key] = st;
			}
			clientStats = smap;
			toast.success('Stream client latencies updated');
		} catch (e) {
			toast.error(String(e));
		} finally {
			benchmarkingClients = false;
		}
	}

	async function toggleAutoRank(on: boolean) {
		autoRankClients = on;
		settings.stream_client_auto_rank = on ? 'true' : 'false';
		await api.setSetting('stream_client_auto_rank', settings.stream_client_auto_rank);
		toast.success(on ? 'Auto-ranking enabled' : 'Custom stream client priority active');
	}

	function moveClientUp(index: number) {
		if (index <= 0) return;
		const next = [...clients];
		const temp = next[index];
		next[index] = next[index - 1];
		next[index - 1] = temp;
		clients = next;
		saveStreamClientPriority();
	}

	function moveClientDown(index: number) {
		if (index >= clients.length - 1) return;
		const next = [...clients];
		const temp = next[index];
		next[index] = next[index + 1];
		next[index + 1] = temp;
		clients = next;
		saveStreamClientPriority();
	}

	async function saveStreamClientPriority() {
		settings.stream_client_priority = JSON.stringify(clients);
		await api.setSetting('stream_client_priority', settings.stream_client_priority);
	}

	async function toggleClient(name: string) {
		const set = new Set(disabled);
		if (set.has(name)) set.delete(name);
		else set.add(name);
		settings.disabled_stream_clients = [...set].join(',');
		await api.setSetting('disabled_stream_clients', settings.disabled_stream_clients);
	}

	async function saveProxy() {
		settings.proxy = proxyInput.trim();
		await api.setSetting('proxy', settings.proxy);
		toast.success('Proxy saved — restart to apply');
	}

	async function doClearCaches() {
		clearing = true;
		try {
			await api.clearCaches();
			toast.success('Caches cleared');
		} finally {
			clearing = false;
		}
	}

	function applyMaxPerformance() {
		if (theme.id === 'glassy') {
			toggleGlassyTheme(false);
		}
		setAppearance({
			reduceTransparency: true,
			reduceMotion: true,
			artworkBackground: false,
			artworkAccent: false
		});
		setAnimatedArtwork(false);
		setMusicVideos(false);
		toast.success('Applied Maximum Performance profile');
	}

	function applyBalanced() {
		if (theme.id === 'glassy') {
			toggleGlassyTheme(false);
		}
		setAppearance({
			reduceTransparency: false,
			reduceMotion: false,
			artworkBackground: false
		});
		setAnimatedArtwork(false);
		toast.success('Applied Balanced profile (Default)');
	}

	function applyHighQuality() {
		toggleGlassyTheme(true);
		setAnimatedArtwork(true);
		setAppearance({
			reduceTransparency: false,
			reduceMotion: false,
			artworkBackground: true
		});
		toast.success('Applied High Quality profile (Glassy theme, Animated BG, Artwork Wash)');
	}
	function resetGlassyVisuals() {
		setAppearance({
			glassyWarp: 1.5,
			glassySpeed: 0.5,
			glassyLightness: 0.45,
			glassyBlur: 50,
			glassySaturation: 1.0
		});
		toast.success('Reset Glassy theme background settings');
	}

	function resetFullscreenVisuals() {
		setAppearance({
			fullscreenWarp: 1.6,
			fullscreenSpeed: 0.6,
			fullscreenLightness: 0.45,
			fullscreenBlur: 64,
			fullscreenSaturation: 1.0
		});
		toast.success('Reset Fullscreen player background settings');
	}

	function resetTranslucencyVisuals() {
		setAppearance({
			dialogOpacity: 0.80,
			sidebarOpacity: 0.60,
			cardOpacity: 0.80,
			overlayDimming: 0.25
		});
		toast.success('Reset translucency & opacity settings');
	}

	const APPEARANCE_SECTIONS = [
		{ id: 'sec-app-layout', label: 'App Layout' },
		{ id: 'sec-theme', label: 'Theme & Accent' },
		{ id: 'sec-player', label: 'Player View' },
		{ id: 'sec-translucency', label: 'Translucency', extremeOnly: true },
		{ id: 'sec-glassy', label: 'Glassy Warp', extremeOnly: true },
		{ id: 'sec-fullscreen', label: 'Fullscreen Player', extremeOnly: true },
		{ id: 'sec-typography', label: 'Typography' },
		{ id: 'sec-layout', label: 'Layout & Icons' }
	];
	const visibleAppearanceSections = $derived(
		APPEARANCE_SECTIONS.filter((s) => !s.extremeOnly || prefs.customizationMode === 'extreme')
	);
	let activeAppearanceSection = $state('sec-theme');
	let collapsedCategories = $state<Record<string, boolean>>({});
	let settingsScrollEl = $state<HTMLDivElement | null>(null);
	let appearanceScrollEl = $state<HTMLDivElement | null>(null);

	function scrollToAppearanceSection(id: string) {
		activeAppearanceSection = id;
		const el = document.getElementById(id);
		const container = appearanceScrollEl ?? settingsScrollEl;
		if (el && container) {
			const containerRect = container.getBoundingClientRect();
			const elRect = el.getBoundingClientRect();
			const targetScroll = container.scrollTop + (elRect.top - containerRect.top) - 16;
			container.scrollTo({ top: targetScroll, behavior: 'smooth' });
		}
	}

	function toggleAllCategories(collapse: boolean) {
		for (const s of visibleAppearanceSections) {
			collapsedCategories[s.id] = collapse;
		}
	}
</script>

<!-- One row shape for the whole modal: label and description on the left, the control on the right,
     and an optional block underneath for the things that expand (color picker, font input, lists). -->
{#snippet row(o: {
	title: string;
	desc?: string;
	badge?: string;
	badgeVariant?: 'default' | 'performance' | 'warning' | 'saving' | 'info';
	control?: Snippet;
	below?: Snippet;
	tall?: boolean;
})}
	<div class="px-4 py-3.5">
		<div class="flex {o.tall ? 'items-start' : 'items-center'} justify-between gap-6">
			<div class="min-w-0">
				<div class="flex items-center gap-2 flex-wrap">
					<span class="text-sm font-medium">{o.title}</span>
					{#if o.badge}
						<span
							class="rounded-full px-2 py-0.5 text-[10px] font-semibold tracking-wide {o.badgeVariant === 'performance'
								? 'bg-amber-500/15 text-amber-600 dark:text-amber-400 border border-amber-500/25'
								: o.badgeVariant === 'warning'
									? 'bg-rose-500/15 text-rose-600 dark:text-rose-400 border border-rose-500/25'
									: o.badgeVariant === 'saving'
										? 'bg-emerald-500/15 text-emerald-600 dark:text-emerald-400 border border-emerald-500/25'
										: o.badgeVariant === 'info'
											? 'bg-sky-500/15 text-sky-600 dark:text-sky-400 border border-sky-500/25'
											: 'bg-primary/12 text-primary'}"
						>
							{o.badge}
						</span>
					{/if}
				</div>
				{#if o.desc}
					<p class="mt-1 max-w-prose text-xs leading-relaxed text-muted-foreground">{o.desc}</p>
				{/if}
			</div>
			{#if o.control}
				<div class="shrink-0">{@render o.control()}</div>
			{/if}
		</div>
		{#if o.below}
			<div class="mt-3">{@render o.below()}</div>
		{/if}
	</div>
{/snippet}

<svelte:window onkeydown={recordingAction ? onKeyRecord : undefined} />

<Dialog.Root bind:open={ui.settingsOpen}>
	<Dialog.Content class="settings-dialog gap-0 overflow-hidden p-0 transition-all duration-200 border border-border/80 shadow-2xl {isMaximized ? 'w-[98vw] max-w-[98vw] sm:max-w-[98vw] lg:max-w-[98vw] xl:max-w-[98vw] h-[96vh] max-h-[96vh] rounded-xl' : (tab === 'themes' ? 'w-[95vw] sm:max-w-5xl lg:max-w-6xl xl:max-w-[78rem] 2xl:max-w-[86rem] h-[min(48rem,88vh)] max-h-[88vh] rounded-2xl' : 'w-[94vw] sm:max-w-4xl lg:max-w-5xl xl:max-w-[70rem] h-[min(46rem,86vh)] max-h-[86vh] rounded-2xl')}">
		<Dialog.Description class="sr-only">Application settings</Dialog.Description>

		<!-- Maximize / Restore window button placed next to Close button -->
		<Button
			variant="ghost"
			size="icon-sm"
			class="absolute top-4 right-12 z-50 text-muted-foreground hover:text-foreground cursor-pointer transition-colors"
			onclick={toggleMaximize}
			title={isMaximized ? "Restore settings window" : "Maximize settings window"}
			aria-label={isMaximized ? "Restore" : "Maximize"}
		>
			<HugeiconsIcon icon={isMaximized ? MinimizeScreenIcon : SquareIcon} size={15} strokeWidth={2} />
		</Button>

		<div class="flex h-full min-h-0 overflow-hidden">
			<!-- Tab rail -->
			<nav class="settings-nav-rail flex w-60 shrink-0 flex-col border-r border-border/30 p-3.5 backdrop-blur-3xl min-h-0 overflow-y-auto">
				<Dialog.Title class="px-3 pt-3 pb-2 font-heading text-base font-semibold text-foreground">
					Settings
				</Dialog.Title>
				<div class="px-1 pb-2.5">
					<input
						type="search"
						bind:value={settingsSearch}
						placeholder="Search settings…"
						aria-label="Search settings"
						onkeydown={(e) => {
							if (e.key === 'Escape' && settingsSearch) {
								e.stopPropagation();
								settingsSearch = '';
							} else if (e.key === 'Enter' && settingsSearchMatches.length > 0) {
								tab = settingsSearchMatches[0].tab;
								settingsSearch = '';
							}
						}}
						class="w-full rounded-lg border border-border/50 bg-background/60 px-2.5 py-1.5 text-xs text-foreground placeholder:text-muted-foreground/70 focus:border-primary/60 focus:outline-none"
					/>
				</div>
				{#if settingsSearch.trim()}
					<div class="flex flex-col gap-0.5">
						{#if settingsSearchMatches.length === 0}
							<p class="px-3 py-2 text-xs text-muted-foreground">No matching settings</p>
						{:else}
							{#each settingsSearchMatches as match (match.tab + match.title)}
								<button
									onclick={() => {
										tab = match.tab;
										settingsSearch = '';
									}}
									class="flex w-full cursor-pointer flex-col rounded-lg px-3 py-1.5 text-left transition-colors hover:bg-white/10"
								>
									<span class="truncate text-xs font-medium text-foreground">{match.title}</span>
									<span class="truncate text-[10px] text-muted-foreground">
										{TABS.find((t) => t.id === match.tab)?.label}
									</span>
								</button>
							{/each}
						{/if}
					</div>
				{:else}
				<div class="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto pr-0.5">
					{#each TAB_SECTIONS as section (section)}
						<div class="flex flex-col gap-0.5">
							<span class="px-3 pt-1 pb-0.5 text-[10px] font-semibold uppercase tracking-wider text-muted-foreground/70">
								{section}
							</span>
							{#each TABS.filter((t) => t.section === section) as t (t.id)}
								<button
									onclick={() => (tab = t.id)}
									aria-current={tab === t.id}
									class="flex w-full cursor-pointer items-center gap-2.5 rounded-lg px-3 py-1.5 text-left text-sm font-medium transition-colors {tab ===
									t.id
										? 'bg-white/15 dark:bg-white/10 text-foreground shadow-xs ring-1 ring-white/10 font-semibold'
										: 'text-muted-foreground hover:bg-white/5 hover:text-foreground'}"
								>
									{#if t.customIcon}
										<t.customIcon class="h-[17px] w-[17px] shrink-0 {tab === t.id ? 'text-primary' : ''}" />
									{:else if t.icon}
										<HugeiconsIcon
											icon={t.icon}
											size={17}
											strokeWidth={2}
											class={tab === t.id ? 'text-primary' : ''}
										/>
									{/if}
									<span class="truncate">{t.label}</span>
								</button>
							{/each}
						</div>
					{/each}
				</div>
				{/if}
				{#if version}
					<span class="mt-auto px-3 pb-1 text-[11px] text-muted-foreground">v{version}</span>
				{/if}
			</nav>

			<!-- Content pane. min-w-0: a flex child's min-width is auto, so without it one wide row
			     (a long font name, a long path) widens the pane and pushes every tab off the modal. -->
			<div class="settings-content-pane relative flex min-w-0 min-h-0 flex-1 flex-col overflow-hidden">
				<!-- Header with generous top padding matching desired.png and no dividing border -->
				<!-- svelte-ignore a11y_no_static_element_interactions -->
				<header
					class="shrink-0 px-8 pt-8 pb-3 pr-24 cursor-default select-none"
					ondblclick={toggleMaximize}
				>
					<h2 class="text-base font-bold tracking-tight text-foreground">{currentTab.label}</h2>
					<p class="mt-0.5 truncate text-xs text-muted-foreground">{currentTab.hint}</p>
				</header>

				<div
					bind:this={settingsScrollEl}
					class="relative min-w-0 min-h-0 flex-1 {tab === 'themes' ? 'overflow-hidden flex flex-col' : 'overflow-y-auto overscroll-contain px-8 pb-12'}"
				>
					{#if !loaded}
						<p class="text-sm text-muted-foreground">Loading…</p>
					{:else if tab === 'general'}
						<!-- The shortcuts list has no other entry point in the chrome. Closing settings
						     first: two stacked dialogs would trap focus in the wrong one. -->
						<button
							type="button"
							class="mb-5 inline-flex items-center gap-2 rounded-full border border-border/60 bg-muted/40 dark:bg-muted/20 backdrop-blur-xs px-3 py-1 text-xs text-muted-foreground transition-colors hover:bg-muted/70 hover:text-foreground"
							onclick={() => {
								ui.settingsOpen = false;
								ui.shortcutsOpen = true;
							}}
						>
							<HugeiconsIcon icon={KeyboardIcon} class="h-3.5 w-3.5" />
							Open the keyboard shortcuts with <kbd class="font-mono font-medium">{MOD}H</kbd>
						</button>
						<section class={GROUP}>
							<h3 class={LABEL}>
								Activity
							</h3>

							<div class={CARD}>
								{@render row({
									title: 'Watch history',
									desc: 'Register plays in your YouTube Music history. Needs sign-in.',
									control: historySwitch
								})}
								{@render row({
									title: 'Last.fm scrobbling',
									desc: lastfmConnected
										? `Connected and scrobbling as ${lastfmUser}.`
										: 'Connect your Last.fm account to scrobble songs and update now playing.',
									control: lastfmButton
								})}
							</div>
						</section>

						<section class={GROUP}>
							<h3 class={LABEL}>
								Library
							</h3>

							<div class={CARD}>
								{@render row({
									title: 'On Repeat track count',
									desc: 'How many most-played songs to include in your On Repeat list (default: 50).',
									control: onRepeatLimitSelector
								})}
							</div>
						</section>

						<section class={GROUP}>
							<h3 class={LABEL}>
								System
							</h3>

							<div class={CARD}>
								{@render row({
									title: 'Close to tray',
									desc: 'Closing the window keeps music playing in the background. Restore or quit from the tray icon.',
									control: traySwitch
								})}
								{@render row({
									title: 'Start on login',
									desc: 'Launch Nocturne automatically when you log in.',
									control: autostartSwitch
								})}
								{#if autostartOn}
									{@render row({
										title: 'Start minimized to tray',
										desc: 'Keep Nocturne minimized to the system tray on startup.',
										control: startMinimizedSwitch
									})}
								{/if}
								{@render row({
									title: 'Song notifications',
									desc: 'Show an OS notification whenever a new track starts playing and Nocturne is in the background.',
									control: trackNotificationsSwitch
								})}
							</div>
						</section>

						<section class="mt-6">
							<h3 class="mb-2 text-xs font-semibold uppercase tracking-wider text-muted-foreground">
								Setup
							</h3>
							<div class="flex items-center justify-between rounded-xl border border-border/60 bg-muted/20 px-4 py-3">
								<div>
									<div class="text-sm font-medium">Welcome & Onboarding</div>
									<div class="text-xs text-muted-foreground">
										Re-run the initial setup to choose your music source, layout, theme, and sync options.
									</div>
								</div>
								<Button
									size="sm"
									variant="outline"
									onclick={() => {
										ui.settingsOpen = false;
										ui.onboardingOpen = true;
									}}
								>
									Replay Onboarding
								</Button>
							</div>
						</section>

					{:else if tab === 'themes'}
						<div class="flex min-h-0 min-w-0 flex-1 overflow-hidden">
							<!-- Left column: Scrollable customization options list -->
							<div class="relative min-w-0 min-h-0 flex-1">
								<div
									bind:this={appearanceScrollEl}
									class="h-full min-w-0 min-h-0 overflow-y-auto overscroll-contain px-8 pr-12 pt-1 pb-12"
									onscroll={(e) => {
										const target = e.currentTarget;
										const containerRect = target.getBoundingClientRect();
										for (const s of visibleAppearanceSections) {
											const el = document.getElementById(s.id);
											if (el) {
												const rect = el.getBoundingClientRect();
												if (rect.top - containerRect.top <= 140 && rect.bottom - containerRect.top > 40) {
													activeAppearanceSection = s.id;
												}
											}
										}
									}}
								>
						<!-- Device Link Theme Sync -->
						<div class="mb-4 flex items-center justify-between gap-4 rounded-xl border border-border/80 bg-card/60 p-3 backdrop-blur-md">
							<div>
								<div class="text-xs font-semibold uppercase tracking-wider text-foreground">Match Linked Devices</div>
								<div class="text-xs text-muted-foreground">
									Sync colour scheme, light/dark mode, and accent with paired Nocturne mobile &amp; PC devices.
								</div>
							</div>
							<Switch
								checked={link.matchTheme}
								onCheckedChange={(on) => {
									link.matchTheme = on;
									api.linkSetMatchTheme(on).catch(() => {});
								}}
							/>
						</div>

						<!-- Customization Mode Segmented Switch -->
						<div class="mb-4 flex items-center justify-between rounded-xl border border-border/80 bg-card/60 p-3 backdrop-blur-md">
							<div>
								<div class="text-xs font-semibold uppercase tracking-wider text-foreground">Customization Mode</div>
								<div class="text-xs text-muted-foreground">
									{prefs.customizationMode === 'basic'
										? 'Basic mode: Clean, curated defaults without overwhelming knobs.'
										: 'Extreme mode: Unlocks all fine-grained sliders, shader controls, and individual toggles.'}
								</div>
							</div>
							<div class="flex items-center rounded-lg border border-border/80 bg-muted/60 p-0.5">
								<button
									type="button"
									class="px-3 py-1 text-xs font-medium rounded-md transition-all cursor-pointer {prefs.customizationMode === 'basic' ? 'bg-primary text-primary-foreground shadow-sm' : 'text-muted-foreground hover:text-foreground'}"
									onclick={() => setCustomizationMode('basic')}
								>
									Basic
								</button>
								<button
									type="button"
									class="px-3 py-1 text-xs font-medium rounded-md transition-all cursor-pointer {prefs.customizationMode === 'extreme' ? 'bg-primary text-primary-foreground shadow-sm' : 'text-muted-foreground hover:text-foreground'}"
									onclick={() => setCustomizationMode('extreme')}
								>
									Extreme
								</button>
							</div>
						</div>

						<!-- Expand / Collapse all controls header -->
						<div class="mb-4 flex items-center justify-between px-1">
							<span class="text-xs text-muted-foreground">Customize colors, fonts, translucency, and visuals.</span>
							<div class="flex items-center gap-2">
								<button
									type="button"
									onclick={() => toggleAllCategories(false)}
									class="text-[11px] font-medium text-muted-foreground hover:text-foreground cursor-pointer transition-colors"
								>
									Expand all
								</button>
								<span class="text-border text-xs">•</span>
								<button
									type="button"
									onclick={() => toggleAllCategories(true)}
									class="text-[11px] font-medium text-muted-foreground hover:text-foreground cursor-pointer transition-colors"
								>
									Collapse all
								</button>
								<span class="text-border text-xs">•</span>
								<button
									type="button"
									onclick={() => (showThemePreview = !showThemePreview)}
									class="inline-flex items-center gap-1.5 text-[11px] font-medium text-muted-foreground hover:text-foreground cursor-pointer transition-colors"
									title={showThemePreview ? 'Hide theme preview panel' : 'Show theme preview panel'}
								>
									<HugeiconsIcon icon={showThemePreview ? ViewOffSlashIcon : ViewIcon} size={12} strokeWidth={2} />
									{showThemePreview ? 'Hide preview' : 'Show preview'}
								</button>
							</div>
						</div>

						<div class="space-y-6">
							<!-- 0. App Layout -->
							<section id="sec-app-layout" class="{GROUP} scroll-mt-3">
								<button
									type="button"
									onclick={() => (collapsedCategories['sec-app-layout'] = !collapsedCategories['sec-app-layout'])}
									class="group/cat mb-2 flex w-full cursor-pointer items-center justify-between px-1 text-left text-[11px] font-semibold uppercase tracking-[0.08em] text-muted-foreground transition-colors hover:text-foreground"
								>
									<div class="flex items-center gap-1.5">
										<HugeiconsIcon
											icon={collapsedCategories['sec-app-layout'] ? ArrowRight01Icon : ArrowDown01Icon}
											class="h-3.5 w-3.5 text-muted-foreground transition-transform group-hover/cat:text-foreground"
										/>
										<span>App Layout</span>
									</div>
									<span class="text-[10px] font-normal lowercase tracking-normal text-muted-foreground/60 group-hover/cat:text-primary">
										{collapsedCategories['sec-app-layout'] ? 'expand' : 'collapse'}
									</span>
								</button>
								{#if !collapsedCategories['sec-app-layout']}
									<div class={CARD}>
										{@render row({
											title: 'Interface Layout Style',
											desc: 'Choose between the signature Nocturne glassmorphic interface and the Cupertino-inspired Apple Music pill dock.',
											below: appLayoutSelector,
											tall: true
										})}
										{@render row({
											title: 'Fullscreen Mode Layout',
											desc: 'Choose between Nocturne\'s theater view and Spotify\'s minimalist centered artwork with auto-hiding slide-up controls.',
											below: fullscreenLayoutSelector,
											tall: true
										})}
										{@render row({
											title: 'App Logo Style',
											desc: 'Crisp vector Nocturne mark — choose between the classic dark squircle badge or a minimal monochrome crescent.',
											control: logoStyleSelector,
											tall: true
										})}
									</div>
								{/if}
							</section>

							<!-- 1. Theme & Accent Color -->
							<section id="sec-theme" class="{GROUP} scroll-mt-3">
							<button
								type="button"
								onclick={() => (collapsedCategories['sec-theme'] = !collapsedCategories['sec-theme'])}
								class="group/cat mb-2 flex w-full cursor-pointer items-center justify-between px-1 text-left text-[11px] font-semibold uppercase tracking-[0.08em] text-muted-foreground transition-colors hover:text-foreground"
							>
								<div class="flex items-center gap-1.5">
									<HugeiconsIcon
										icon={collapsedCategories['sec-theme'] ? ArrowRight01Icon : ArrowDown01Icon}
										class="h-3.5 w-3.5 text-muted-foreground transition-transform group-hover/cat:text-foreground"
									/>
									<span>Theme & Accent</span>
								</div>
								<span class="text-[10px] font-normal lowercase tracking-normal text-muted-foreground/60 group-hover/cat:text-primary">
									{collapsedCategories['sec-theme'] ? 'expand' : 'collapse'}
								</span>
							</button>
							{#if !collapsedCategories['sec-theme']}
								<div class={CARD}>
									{@render row({
										title: 'Theme presets',
										desc: 'Pick a curated color theme palette for the whole interface.',
										below: themeBoxes,
										tall: true
									})}
									{@render row({
										title: 'Appearance mode',
										desc: 'Choose light, dark, or sync with your system theme.',
										below: modePicker
									})}
									{@render row({
										title: 'Accent color',
										desc: 'Buttons, highlights, rings and sidebar elements. Applies over any preset.',
										below: accentSwatches
									})}
									{@render row({
										title: 'Background tint',
										desc:
											theme.id === 'monochrome'
												? 'Shades the greys: surfaces, borders and secondary text.'
												: `Only shades the default monochrome palette, ${currentTheme.label} brings its own colors.`,
										control: tintSlider
									})}
									{@render row({
										title: 'Roundness',
										desc: 'Corner radius in pixels (px) of cards, buttons and artwork.',
										control: radiusSlider
									})}
									{@render row({
										title: 'Seekbar style',
										desc: 'Choose how audio progress and seeking are displayed: classic progress line or interactive audio waveform.',
										below: seekbarStyleSelector,
										tall: true
									})}
								</div>
							{/if}
						</section>

							<!-- 2. Player View & Effects -->
						<section id="sec-player" class="{GROUP} scroll-mt-3">
							<button
								type="button"
								onclick={() => (collapsedCategories['sec-player'] = !collapsedCategories['sec-player'])}
								class="group/cat mb-2 flex w-full cursor-pointer items-center justify-between px-1 text-left text-[11px] font-semibold uppercase tracking-[0.08em] text-muted-foreground transition-colors hover:text-foreground"
							>
								<div class="flex items-center gap-1.5">
									<HugeiconsIcon
										icon={collapsedCategories['sec-player'] ? ArrowRight01Icon : ArrowDown01Icon}
										class="h-3.5 w-3.5 text-muted-foreground transition-transform group-hover/cat:text-foreground"
									/>
									<span>Player View & Effects</span>
								</div>
								<span class="text-[10px] font-normal lowercase tracking-normal text-muted-foreground/60 group-hover/cat:text-primary">
									{collapsedCategories['sec-player'] ? 'expand' : 'collapse'}
								</span>
							</button>
							{#if !collapsedCategories['sec-player']}
								<div class={CARD}>
									{@render row({
										title: 'Open the player when you press play',
										desc: 'On, playing a song, album or playlist opens the now playing sidebar beside the main content. Off, it starts playing and you stay on the current page.',
										control: openPlayerSwitch,
										tall: true
									})}
									{@render row({
										title: 'Queue and lyrics in the player view',
										desc: "On, the player view carries them as tabs and the bar's two buttons switch between them. Off, those buttons only ever open the side panels, which stay open over the player view so you can see both at once.",
										control: tabbedSwitch,
										tall: true
									})}
									{@render row({
										title: 'Artwork background',
										badge: 'Moderate GPU',
										badgeVariant: 'performance',
										desc: "Tint the player view with the playing track's cover, blurred. Off leaves it plain.",
										control: artworkBgSwitch,
										tall: true
									})}
									{@render row({
										title: 'Animated Fullscreen Background',
										badge: 'High GPU',
										badgeVariant: 'performance',
										desc: 'Display real-time fluid GPU shaders and domain-warped blur behind the fullscreen player.',
										control: animatedArtworkSwitch,
										tall: true
									})}
									{@render row({
										title: 'Beat-Reactive Visualizer Blur',
										desc: 'Accelerates the blurred moving background smoothly on kicks and bass drops using live audio.',
										control: beatReactiveBgSwitch,
										tall: true
									})}
									{@render row({
										title: 'Animated Album Art (Canvases)',
										badge: 'Motion Video',
										badgeVariant: 'performance',
										desc: 'Play looping motion artwork and video covers from Tidal, Nocturne & streaming providers in the Now Playing sidebar and theater player.',
										control: animatedAlbumArtSwitch,
										tall: true
									})}
									{@render row({
										title: 'Adapt colors to artwork',
										badge: 'CPU Sampling',
										badgeVariant: 'warning',
										desc: "Recolor the app from the playing track's cover: accent, surfaces and borders, fading between tracks. Off keeps the selected theme's own colors.",
										control: artworkAccentSwitch,
										tall: true
									})}
									{@render row({
										title: 'Reduce transparency & blur',
										badge: 'Saves GPU & Battery',
										badgeVariant: 'saving',
										desc: 'Disables full-window backdrop-filter blurs and translucent glass surfaces across the app for significant rendering performance gains.',
										control: reduceTransparencySwitch,
										tall: true
									})}
									{@render row({
										title: 'Reduce animations & motion',
										badge: 'Saves CPU',
										badgeVariant: 'saving',
										desc: 'Disables UI transitions, marquee auto-scroll tickers, and spring animations for instant, lightweight response.',
										control: reduceMotionSwitch,
										tall: true
									})}
									{@render row({
										title: 'Reset customization',
										desc: 'Drop the color, roundness and font overrides. Keeps the preset.',
										control: resetButton
									})}
								</div>
							{/if}
						</section>

						{#if prefs.customizationMode === 'extreme'}
							<!-- 3. Translucency & Opacity (placed right above warp animation settings) -->
							<section id="sec-translucency" class="{GROUP} scroll-mt-3">
								<button
									type="button"
									onclick={() => (collapsedCategories['sec-translucency'] = !collapsedCategories['sec-translucency'])}
									class="group/cat mb-2 flex w-full cursor-pointer items-center justify-between px-1 text-left text-[11px] font-semibold uppercase tracking-[0.08em] text-muted-foreground transition-colors hover:text-foreground"
								>
									<div class="flex items-center gap-1.5">
										<HugeiconsIcon
											icon={collapsedCategories['sec-translucency'] ? ArrowRight01Icon : ArrowDown01Icon}
											class="h-3.5 w-3.5 text-muted-foreground transition-transform group-hover/cat:text-foreground"
										/>
										<span>Translucency & Opacity</span>
									</div>
									<span class="text-[10px] font-normal lowercase tracking-normal text-muted-foreground/60 group-hover/cat:text-primary">
										{collapsedCategories['sec-translucency'] ? 'expand' : 'collapse'}
									</span>
								</button>
								{#if !collapsedCategories['sec-translucency']}
									<div class={CARD}>
										{@render row({
											title: 'Settings content opacity',
											desc: 'Controls how translucent or opaque the settings content panel is (macOS vibrant style).',
											control: dialogOpacitySlider,
											tall: true
										})}
										{@render row({
											title: 'Navigation sidebar rail opacity',
											desc: 'Controls the transparency level of the left navigation sidebar column.',
											control: sidebarOpacitySlider,
											tall: true
										})}
										{@render row({
											title: 'Card & surface opacity',
											desc: 'Adjusts background opacity for settings cards and elevated rows.',
											control: cardOpacitySlider,
											tall: true
										})}
										{@render row({
											title: 'Dialog backdrop dimming',
											desc: 'Dimming intensity applied behind open modals and dialogs.',
											control: overlayDimmingSlider,
											tall: true
										})}
										{@render row({
											title: 'Reset translucency',
											desc: 'Restore default settings window opacity (80% content, 60% sidebar, 25% scrim).',
											control: resetTranslucencyButton
										})}
									</div>
								{/if}
							</section>

							<!-- 4. Glassy Theme Background -->
							<section id="sec-glassy" class="{GROUP} scroll-mt-3">
								<button
									type="button"
									onclick={() => (collapsedCategories['sec-glassy'] = !collapsedCategories['sec-glassy'])}
									class="group/cat mb-2 flex w-full cursor-pointer items-center justify-between px-1 text-left text-[11px] font-semibold uppercase tracking-[0.08em] text-muted-foreground transition-colors hover:text-foreground"
								>
									<div class="flex items-center gap-1.5">
										<HugeiconsIcon
											icon={collapsedCategories['sec-glassy'] ? ArrowRight01Icon : ArrowDown01Icon}
											class="h-3.5 w-3.5 text-muted-foreground transition-transform group-hover/cat:text-foreground"
										/>
										<span>Glassy Theme Background (Ambient App Wash)</span>
									</div>
									<span class="text-[10px] font-normal lowercase tracking-normal text-muted-foreground/60 group-hover/cat:text-primary">
										{collapsedCategories['sec-glassy'] ? 'expand' : 'collapse'}
									</span>
								</button>
								{#if !collapsedCategories['sec-glassy']}
									<div class={CARD}>
										{@render row({
											title: 'Warping intensity',
											desc: 'Controls the fluid wave distortion and liquid displacement in the ambient app background.',
											control: glassyWarpSlider,
											tall: true
										})}
										{@render row({
											title: 'Animation speed',
											desc: 'Sets the speed of fluid wave motion and liquid warping in the ambient background.',
											control: glassySpeedSlider,
											tall: true
										})}
										{@render row({
											title: 'Brightness & opacity',
											desc: 'Adjusts how brightly the ambient album art shines through behind the UI.',
											control: glassyLightnessSlider,
											tall: true
										})}
										{@render row({
											title: 'Blur radius',
											desc: 'Sets the gaussian blur radius applied over the ambient background art.',
											control: glassyBlurSlider,
											tall: true
										})}
										{@render row({
											title: 'Saturation',
											desc: 'Controls color vibrancy in the background wash.',
											control: glassySaturationSlider,
											tall: true
										})}
										{@render row({
											title: 'Reset Glassy background',
											desc: 'Restore default warp intensity, speed, brightness, blur radius and saturation.',
											control: resetGlassyButton
										})}
									</div>
								{/if}
							</section>

							<!-- 5. Fullscreen Player Background -->
							<section id="sec-fullscreen" class="{GROUP} scroll-mt-3">
								<button
									type="button"
									onclick={() => (collapsedCategories['sec-fullscreen'] = !collapsedCategories['sec-fullscreen'])}
									class="group/cat mb-2 flex w-full cursor-pointer items-center justify-between px-1 text-left text-[11px] font-semibold uppercase tracking-[0.08em] text-muted-foreground transition-colors hover:text-foreground"
								>
									<div class="flex items-center gap-1.5">
										<HugeiconsIcon
											icon={collapsedCategories['sec-fullscreen'] ? ArrowRight01Icon : ArrowDown01Icon}
											class="h-3.5 w-3.5 text-muted-foreground transition-transform group-hover/cat:text-foreground"
										/>
										<span>Fullscreen Player Background</span>
									</div>
									<span class="text-[10px] font-normal lowercase tracking-normal text-muted-foreground/60 group-hover/cat:text-primary">
										{collapsedCategories['sec-fullscreen'] ? 'expand' : 'collapse'}
									</span>
								</button>
								{#if !collapsedCategories['sec-fullscreen']}
									<div class={CARD}>
										{@render row({
											title: 'Warping intensity',
											desc: 'Controls the fluid wave distortion behind fullscreen lyrics and player.',
											control: fullscreenWarpSlider,
											tall: true
										})}
										{@render row({
											title: 'Animation speed',
											desc: 'Sets the speed of fluid wave motion behind the fullscreen player.',
											control: fullscreenSpeedSlider,
											tall: true
										})}
										{@render row({
											title: 'Brightness & opacity',
											desc: 'Adjusts background brightness and opacity in fullscreen mode.',
											control: fullscreenLightnessSlider,
											tall: true
										})}
										{@render row({
											title: 'Blur radius',
											desc: 'Sets the gaussian blur radius applied over fullscreen background artwork.',
											control: fullscreenBlurSlider,
											tall: true
										})}
										{@render row({
											title: 'Saturation',
											desc: 'Controls color vibrancy behind fullscreen playback.',
											control: fullscreenSaturationSlider,
											tall: true
										})}
										{@render row({
											title: 'Reset Fullscreen background',
											desc: 'Restore default warp intensity, speed, brightness, blur radius and saturation.',
											control: resetFullscreenButton
										})}
									</div>
								{/if}
							</section>
						{/if}

						<!-- 6. Typography (moved down above Layout & Icons) -->
						<section id="sec-typography" class="{GROUP} scroll-mt-3">
							<button
								type="button"
								onclick={() => (collapsedCategories['sec-typography'] = !collapsedCategories['sec-typography'])}
								class="group/cat mb-2 flex w-full cursor-pointer items-center justify-between px-1 text-left text-[11px] font-semibold uppercase tracking-[0.08em] text-muted-foreground transition-colors hover:text-foreground"
							>
								<div class="flex items-center gap-1.5">
									<HugeiconsIcon
										icon={collapsedCategories['sec-typography'] ? ArrowRight01Icon : ArrowDown01Icon}
										class="h-3.5 w-3.5 text-muted-foreground transition-transform group-hover/cat:text-foreground"
									/>
									<span>Typography</span>
								</div>
								<span class="text-[10px] font-normal lowercase tracking-normal text-muted-foreground/60 group-hover/cat:text-primary">
									{collapsedCategories['sec-typography'] ? 'expand' : 'collapse'}
								</span>
							</button>
							{#if !collapsedCategories['sec-typography']}
								<div class={CARD}>
									{#each FONT_ROWS as fr (fr.key)}
										{#snippet pick()}{@render fontSelect(fr.key, fr.label)}{/snippet}
										{#snippet type()}{@render fontInput(fr.key, fr.label)}{/snippet}
										{@render row({
											title: fr.label,
											desc: fr.hint,
											control: pick,
											below: isCustomFont[fr.key] ? type : undefined
										})}
									{/each}
									{@render row({
										title: 'Font files',
										desc: 'Load a .ttf, .otf or .woff from anywhere on this computer. It joins both dropdowns above.',
										control: addFontButton,
										below: custom.fontFiles.length ? fontFileList : undefined
									})}
								</div>
							{/if}
						</section>

						<!-- 7. Layout & Icons -->
						<section id="sec-layout" class="{GROUP} scroll-mt-3">
							<button
								type="button"
								onclick={() => (collapsedCategories['sec-layout'] = !collapsedCategories['sec-layout'])}
								class="group/cat mb-2 flex w-full cursor-pointer items-center justify-between px-1 text-left text-[11px] font-semibold uppercase tracking-[0.08em] text-muted-foreground transition-colors hover:text-foreground"
							>
								<div class="flex items-center gap-1.5">
									<HugeiconsIcon
										icon={collapsedCategories['sec-layout'] ? ArrowRight01Icon : ArrowDown01Icon}
										class="h-3.5 w-3.5 text-muted-foreground transition-transform group-hover/cat:text-foreground"
									/>
									<span>Layout & Icons</span>
								</div>
								<span class="text-[10px] font-normal lowercase tracking-normal text-muted-foreground/60 group-hover/cat:text-primary">
									{collapsedCategories['sec-layout'] ? 'expand' : 'collapse'}
								</span>
							</button>
							{#if !collapsedCategories['sec-layout']}
								<div class={CARD}>
									{@render row({
										title: 'Home button in sidebar',
										desc: 'Move the Home navigation button from the top bar into the left sidebar.',
										control: homeInSidebarSwitch,
										tall: true
									})}
									{@render row({
										title: 'Floating panels',
										desc: 'Choose which surfaces float with rounded corners, margins, and translucent blur.',
										below: floatingPanelsConfig
									})}
									{#if prefs.customizationMode === 'extreme'}
										{@render row({
											title: 'Top titlebar icons',
											desc: 'Choose which action icons appear on the top bar.',
											below: titlebarIconsConfig
										})}
										{@render row({
											title: 'Bottom player bar icons',
											desc: 'Choose which controls appear on the bottom player bar.',
											below: playerbarIconsConfig
										})}
									{/if}
								</div>
							{/if}
						</section>
									</div>
								</div>

								<!-- Quick Section Dots Navigation (Sticky on the right of the scroll column) -->
								<nav class="absolute right-2.5 top-16 z-30 hidden sm:flex flex-col items-center gap-2 rounded-full border border-white/15 dark:border-white/10 bg-card/50 dark:bg-black/50 py-2.5 px-1.5 shadow-lg backdrop-blur-2xl" aria-label="Appearance section dots">
									{#each visibleAppearanceSections as sec}
										<button
											type="button"
											onclick={() => scrollToAppearanceSection(sec.id)}
											class="group relative flex size-5 items-center justify-center rounded-full cursor-pointer transition-transform hover:scale-110 active:scale-95"
											title={sec.label}
											aria-label="Jump to {sec.label}"
										>
											<span class="rounded-full transition-all duration-200 {activeAppearanceSection === sec.id ? 'size-2.5 bg-white dark:bg-white shadow-[0_0_8px_rgba(255,255,255,0.8)]' : 'size-1.5 bg-white/25 dark:bg-white/25 group-hover:bg-white/60'}"></span>
											<!-- Tooltip on hover -->
											<span class="pointer-events-none absolute right-8 whitespace-nowrap rounded-[--radius] border border-border/70 bg-popover/95 px-2 py-0.5 text-[10px] font-semibold text-popover-foreground opacity-0 shadow-sm backdrop-blur-md transition-opacity duration-150 group-hover:opacity-100">
												{sec.label}
											</span>
										</button>
									{/each}
								</nav>
							</div>

							<!-- Right: Persistent Theme Preview Aside -->
							{#if showThemePreview}
								<aside
									class="flex w-72 shrink-0 flex-col gap-4 border-l border-border/60 bg-muted/15 p-5 overflow-y-auto xl:w-80 xl:p-6"
								>
									<div class="flex items-center justify-between px-0.5">
										<div class="flex items-center gap-1.5">
											<h3 class="text-[11px] font-semibold uppercase tracking-[0.08em] text-muted-foreground">Live Preview</h3>
											<span class="rounded-full bg-primary/10 px-2 py-0.5 text-[10px] font-medium text-primary">Live</span>
										</div>
										<Button
											variant="ghost"
											size="icon-xs"
											class="size-6 text-muted-foreground hover:text-foreground cursor-pointer"
											onclick={() => (showThemePreview = false)}
											title="Hide preview panel"
											aria-label="Hide preview panel"
										>
											<HugeiconsIcon icon={Cancel01Icon} size={13} strokeWidth={2} />
										</Button>
									</div>
									<div class="w-full shadow-sm rounded-lg overflow-hidden border border-border/80">
										<ThemeMock id={hoveredTheme ?? theme.id} dark={isDark} overrides={live} {detail} />
									</div>
									<div class="flex min-w-0 flex-col gap-3 flex-1">
										<div class="space-y-1.5">
											<div class="flex items-center gap-2">
												<span
													class="size-2.5 rounded-full ring-1 ring-border"
													style="background: {THEMES.find((t) => t.id === (hoveredTheme ?? theme.id))?.color ?? 'var(--primary)'}"
												></span>
												<span class="text-sm font-semibold text-foreground">
													{THEMES.find((t) => t.id === (hoveredTheme ?? theme.id))?.label ?? 'Theme'}
												</span>
												{#if hoveredTheme && hoveredTheme !== theme.id}
													<span class="rounded-full bg-primary/15 px-2 py-0.5 text-[10px] font-medium text-primary">
														Hover preview
													</span>
												{:else}
													<span class="rounded-full bg-muted px-2 py-0.5 text-[10px] font-medium text-muted-foreground">
														Current theme
													</span>
												{/if}
											</div>
											<p class="text-xs leading-relaxed text-muted-foreground">
												Hover any preset on the left to preview how it styles backgrounds, cards, typography, and highlights. Click to apply.
											</p>
										</div>
										{#if hoveredTheme && hoveredTheme !== theme.id}
											<div>
												<Button size="sm" variant="outline" class="h-7 text-xs cursor-pointer" onclick={() => applyTheme(hoveredTheme!)}>
													Apply {THEMES.find((t) => t.id === hoveredTheme)?.label}
												</Button>
											</div>
										{/if}
										<div class="flex flex-col items-start gap-1.5 mt-auto pt-4 border-t border-border/40">
											<Button variant="outline" size="sm" disabled={isDefaultCustom()} onclick={() => { resetCustom(); toast.success('Customization reset to theme default'); }} class="cursor-pointer">
												<HugeiconsIcon icon={RotateLeft01Icon} size={15} strokeWidth={2} class="mr-1.5" />
												Reset customization
											</Button>
											<p class="text-[11px] leading-relaxed text-muted-foreground">
												Drop the color, roundness, and font overrides. Keeps the preset.
											</p>
										</div>
									</div>
								</aside>
							{/if}
						</div>
					{:else if tab === 'playback'}
						<section class={GROUP}>
							<h3 class={LABEL}>Audio</h3>

							<div class={CARD}>
								{@render row({
									title: 'Crossfade',
									desc: crossfadeSecs === 0 ? 'Off (gapless playback)' : `Smoothly crossfade between songs (${crossfadeSecs}s).`,
									control: crossfadeSlider,
									tall: true
								})}
								{@render row({
									title: 'Automix',
									badge: 'Equal-Power',
									badgeVariant: 'info',
									desc: 'Seamless equal-power transitions between songs using quarter-sine blending without perceived volume drops.',
									control: automixSwitch,
									tall: true
								})}
								{@render row({
									title: 'Volume normalization',
									desc: 'Match loudness across tracks using replay gain / YouTube loudness data. Turn off for untouched audio masters.',
									control: normalizeSwitch,
									tall: true
								})}
								{@render row({
									title: 'Bit-Perfect Audio (Exclusive Mode)',
									badge: 'Audiophile',
									desc: 'Send raw PCM straight to your DAC via WASAPI Exclusive Mode without OS resampling. Bypasses EQ, loudness normalization, audio effects, and software volume.',
									control: bitPerfectSwitch,
									tall: true
								})}
								{@render row({
									title: 'Audio quality',
									badge: 'Network & CPU',
									badgeVariant: 'info',
									desc: 'Preferred stream quality when resolving a track. If the selected resolution is unavailable, the next highest resolution will be picked.',
									control: qualityPicker
								})}
								{@render row({
									title: 'Dolby Atmos',
									badge: 'Spatial Audio',
									badgeVariant: 'info',
									desc: 'When on, prioritize Dolby Atmos spatial streams over Hi-Res / Lossless. Ignored when Hi-Res Lossless is chosen directly.',
									control: dolbyAtmosSwitch,
									tall: true
								})}
								{@render row({
									title: 'Direct addon streaming',
									badge: 'YTM Addons',
									badgeVariant: 'info',
									desc: 'Wait for enabled addons before playback starts instead of starting instantly on Opus and upgrading to Hi-Res / Lossless in the background.',
									control: directAddonStreamingSwitch,
									tall: true
								})}
								{@render row({
									title: 'Audio quality indicator',
									desc: 'Show an audio codec and bitrate badge below the artist name in the bottom player bar.',
									control: showAudioQualitySwitch
								})}
								{@render row({
									title: 'Download audio quality',
									badge: 'Offline Audio',
									badgeVariant: 'info',
									desc: 'Preferred audio resolution when saving songs and playlists to disk.',
									control: downloadQualityPicker
								})}
								{@render row({
									title: 'Always ask download quality',
									desc: 'Prompt with the quality picker dialog each time you download a song or playlist.',
									control: downloadAskSwitch
								})}
								{@render row({
									title: 'Streaming addons',
									badge: communityAddonsEnabled ? 'Active' : 'Disabled',
									badgeVariant: communityAddonsEnabled ? 'info' : 'default',
									desc: 'Connect BitChord-compatible community extensions to stream lossless FLAC, 24-bit Hi-Res, and Dolby Atmos audio.',
									control: openAddonsTabButton
								})}
								{@render row({
									title: 'Music recognition (PC audio Shazam)',
									desc: 'Identify songs playing on your PC or through your microphone with instant Shazam recognition inspired by SongRec.',
									control: pcAudioRecognitionSwitch
								})}
								{@render row({
									title: 'Autoplay',
									desc: 'Keep the music going with similar songs when your queue ends.',
									control: autoplaySwitch
								})}
								{@render row({
									title: 'Resume playback on startup',
									desc: 'Automatically resume playing the restored queue when Nocturne starts.',
									control: resumePlaybackOnStartupSwitch,
									tall: true
								})}
								{@render row({
									title: 'Prevent duplicate tracks in queue',
									desc: "Adding a track that's already in the queue moves it from its old position instead of adding a second copy.",
									control: dupSwitch,
									tall: true
								})}
								{@render row({
									title: 'Pause when other apps play media',
									desc: 'Pause while another app, such as a browser tab or a video player, plays media, and resume when it stops. Notification sounds and games do not count.',
									control: autoPauseSwitch,
									tall: true
								})}
								{@render row({
									title: 'Explicit content filter',
									desc: 'Filter and automatically skip tracks containing explicit lyrics or themes.',
									control: filterExplicitSwitch,
									tall: true
								})}
							</div>
						</section>

						<section class={GROUP}>
							<h3 class={LABEL}>Equalizer</h3>

							<div class={CARD}>
								{@render row({
									title: 'Parametric equalizer',
									badge: '10-Band EQ',
									badgeVariant: 'default',
									desc: 'Custom 10-band equalizer with adjustable frequency gains, preamp, and acoustic genre presets.',
									control: eqSwitch
								})}
								{#if eqEnabled}
									<div class="p-4 space-y-4">
										<!-- Preset and Preamp Header Row -->
										<div class="flex flex-wrap items-center justify-between gap-3 border-b border-border/40 pb-3">
											<div class="flex items-center gap-2">
												<span class="text-xs font-medium text-muted-foreground">Preset:</span>
												<Select.Root
													type="single"
													value={eqPreset}
													onValueChange={(v) => selectEqPreset(v)}
												>
													<Select.Trigger class="h-8 w-36 text-xs bg-muted/40" aria-label="Equalizer preset">
														{eqPreset}
													</Select.Trigger>
													<Select.Content class="max-h-56">
														<Select.Group>
															{#if eqPreset === 'Custom'}
																<Select.Item value="Custom" label="Custom" class="text-xs">Custom</Select.Item>
															{/if}
															{#each EQ_PRESETS as p}
																<Select.Item value={p.name} label={p.name} class="text-xs">{p.name}</Select.Item>
															{/each}
														</Select.Group>
													</Select.Content>
												</Select.Root>
												<Button
													variant="ghost"
													size="icon"
													class="h-8 w-8 cursor-pointer text-muted-foreground hover:text-foreground"
													title="Reset Equalizer to Flat"
													onclick={resetEqualizer}
												>
													<HugeiconsIcon icon={RotateLeft01Icon} size={14} />
												</Button>
											</div>

											<div class="flex items-center gap-2.5">
												<span class="text-xs font-medium text-muted-foreground">Preamp:</span>
												<div class="w-28 sm:w-36">
													<Slider
														type="single"
														min={-12}
														max={6}
														step={0.5}
														value={eqPreamp}
														onValueChange={(val) => setEqPreamp(val)}
														class="cursor-pointer"
													/>
												</div>
												<span class="w-14 text-right font-mono text-xs font-medium {eqPreamp < 0 ? 'text-amber-500/90' : eqPreamp > 0 ? 'text-primary' : 'text-muted-foreground'}">
													{eqPreamp > 0 ? `+${eqPreamp.toFixed(1)}` : eqPreamp.toFixed(1)} dB
												</span>
											</div>
										</div>

										<!-- Frequency Response Curve SVG -->
										<div class="relative overflow-hidden rounded-lg border border-border/40 bg-muted/20 p-2">
											<svg viewBox="0 0 400 80" class="h-20 w-full overflow-visible" preserveAspectRatio="none">
												<defs>
													<linearGradient id="eq-curve-grad" x1="0%" y1="0%" x2="0%" y2="100%">
														<stop offset="0%" stop-color="var(--color-primary, #6366f1)" stop-opacity="0.25" />
														<stop offset="100%" stop-color="var(--color-primary, #6366f1)" stop-opacity="0.0" />
													</linearGradient>
												</defs>
												<!-- 0 dB reference line -->
												<line x1="0" y1="40" x2="400" y2="40" stroke="currentColor" stroke-dasharray="3 3" class="text-muted-foreground/30" stroke-width="1" />
												<!-- +6 dB reference line -->
												<line x1="0" y1="25" x2="400" y2="25" stroke="currentColor" stroke-dasharray="2 4" class="text-muted-foreground/15" stroke-width="0.75" />
												<!-- -6 dB reference line -->
												<line x1="0" y1="55" x2="400" y2="55" stroke="currentColor" stroke-dasharray="2 4" class="text-muted-foreground/15" stroke-width="0.75" />
												<!-- Area Fill -->
												{#if eqCurvePath.area}
													<path d={eqCurvePath.area} fill="url(#eq-curve-grad)" />
												{/if}
												<!-- Curve Stroke -->
												{#if eqCurvePath.line}
													<path d={eqCurvePath.line} fill="none" stroke="var(--color-primary, #6366f1)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
												{/if}
												<!-- Data Points -->
												{#each eqCurvePath.points as pt}
													<circle cx={pt.x} cy={pt.y} r="2.5" class="fill-primary stroke-background" stroke-width="1" />
												{/each}
											</svg>
											<div class="mt-1 flex items-center justify-between px-1 text-[9px] text-muted-foreground/60 font-mono">
												<span>+12 dB</span>
												<span>0 dB (flat)</span>
												<span>-12 dB</span>
											</div>
										</div>

										<!-- 10 Band Vertical Sliders -->
										<div class="grid grid-cols-10 gap-1 sm:gap-2 pt-1">
											{#each eqBands as band, i}
												<!-- svelte-ignore a11y_no_static_element_interactions -->
												<div
													class="group flex flex-col items-center gap-1.5 rounded-lg p-1 transition-colors hover:bg-muted/30"
													ondblclick={() => setEqBandGain(i, 0)}
													title="Double-click to reset band to 0 dB"
												>
													<span class="h-4 text-[10px] font-mono font-medium leading-none {band.gain > 0 ? 'text-primary' : band.gain < 0 ? 'text-muted-foreground' : 'text-muted-foreground/60'}">
														{band.gain > 0 ? `+${band.gain}` : `${band.gain}`}
													</span>
													<div class="h-28 flex items-center justify-center py-1">
														<Slider
															type="single"
															orientation="vertical"
															min={-12}
															max={12}
															step={0.5}
															value={band.gain}
															onValueChange={(val) => setEqBandGain(i, val)}
															class="h-24 min-h-0 data-vertical:min-h-0 cursor-pointer"
														/>
													</div>
													<span class="text-[10px] font-medium tracking-tight text-muted-foreground group-hover:text-foreground">
														{EQ_LABELS[i]}
													</span>
												</div>
											{/each}
										</div>

										<p class="text-center text-[10px] text-muted-foreground/60">
											Tip: Double-click any band slider to quickly reset it to 0 dB.
										</p>
									</div>
								{/if}
							</div>
						</section>

						<section class={GROUP}>
							<h3 class={LABEL}>AI-Generated Music</h3>

							<div class={CARD}>
								<div class="flex items-center justify-between gap-4 px-4 py-3">
									<div class="min-w-0">
										<p class="text-sm font-medium text-foreground">Hide AI-generated music</p>
										<p class="text-xs text-muted-foreground">
											Matching artists (AiSList & SoundProof) are always badged as AI. Turn this on to hide them from lists.
										</p>
									</div>
									<Switch
										checked={aiFilter.hideEnabled}
										onCheckedChange={(on) => setAiHideEnabled(on)}
									/>
								</div>
								<div class="flex items-center justify-between gap-4 border-t border-border/50 px-4 py-3">
									<div class="min-w-0">
										<p class="text-sm font-medium text-foreground">Auto-skip AI-generated tracks</p>
										<p class="text-xs text-muted-foreground">
											Automatically skip tracks by confirmed or manually marked AI artists during playback.
										</p>
									</div>
									<Switch
										checked={aiFilter.autoSkip}
										onCheckedChange={(on) => setAiAutoSkip(on)}
									/>
								</div>
							</div>
						</section>

						<section class={GROUP}>
							<h3 class={LABEL}>Blocked Artists</h3>

							<div class={CARD}>
								{#if blockedArtists.length === 0}
									<p class="px-3 py-3 text-xs text-muted-foreground">
										No blocked artists. You can block artists from any song's ⋯ menu or directly on their artist page.
									</p>
								{:else}
									<div class="space-y-1.5 p-2">
										{#each blockedArtists as bArtist (bArtist.name + (bArtist.id ?? ''))}
											<div class="flex items-center justify-between rounded-lg border border-border/60 bg-muted/30 px-3 py-2">
												<div class="min-w-0 pr-2">
													<p class="truncate text-xs font-semibold text-foreground">{bArtist.name}</p>
													{#if bArtist.id}
														<p class="truncate font-mono text-[10px] text-muted-foreground">{bArtist.id}</p>
													{/if}
												</div>
												<Button
													variant="outline"
													size="sm"
													class="h-7 cursor-pointer text-xs text-destructive hover:bg-destructive/10"
													onclick={() => unblockArtist(bArtist.id || bArtist.name)}
												>
													Unblock
												</Button>
											</div>
										{/each}
									</div>
								{/if}
							</div>
						</section>

						<section class={GROUP}>
							<h3 class={LABEL}>Video</h3>

							<div class={CARD}>
								{@render row({
									title: 'Play music videos',
									badge: 'High GPU & Data',
									badgeVariant: 'performance',
									desc: 'When a track is a music video, the player shows the video instead of the artwork. Uses noticeably more data, hardware video decoding, and battery than audio alone.',
									control: musicVideoSwitch,
									tall: true
								})}
								{@render row({
									title: 'Video quality',
									desc: 'Preferred resolution cap for music videos (Auto / 1080p / 720p / 480p / 360p). Can also be changed directly on the video player.',
									control: videoQualityPicker,
									tall: true
								})}
								{@render row({
									title: 'Hide music videos',
									desc: "Keep only the audio version of a track, so the official video doesn't turn up beside it. Applies to newly loaded content.",
									control: hideVideoSwitch,
									tall: true
								})}
							</div>
						</section>

						<section class={GROUP}>
							<h3 class={LABEL}>Advanced</h3>

							<div class={CARD}>
								{@render row({ title: 'Stream clients', below: clientList })}
							</div>
						</section>

					{:else if tab === 'addons'}
						<section class={GROUP}>
							<h3 class={LABEL}>Community Streaming Addons</h3>

							<div class={CARD}>
								{@render row({
									title: 'Enable Community Addons',
									badge: 'Lossless Audio',
									badgeVariant: 'info',
									desc: 'Resolve high-resolution FLAC / Hi-Res audio streams from BitChord-compatible community streaming addons while retaining YouTube Music recommendations and search.',
									control: communityAddonsMasterSwitch
								})}
								{#if communityAddonsEnabled}
									<div class="p-4 space-y-3">
										<div class="flex items-center justify-between">
											<div>
												<p class="text-xs font-medium text-foreground">Configured Addons</p>
												<p class="text-[11px] text-muted-foreground">Addons are queried in order to resolve lossless audio streams.</p>
											</div>
											<div class="flex items-center gap-2">
												{#if communityAddons.length > 0}
													{#if verifyAllSummary}
														<span
															class="rounded-full px-2 py-0.5 text-[10px] font-medium border {verifyAllSummary.ok
																? 'bg-emerald-500/15 text-emerald-400 border-emerald-500/25'
																: 'bg-destructive/15 text-destructive border-destructive/30'}"
														>
															{verifyAllSummary.text}
														</span>
													{/if}
													<Button
														variant="ghost"
														size="sm"
														class="h-8 gap-1.5 text-xs font-medium cursor-pointer"
														disabled={verifyingAll || verifyingAddonId !== null}
														onclick={handleReverifyAllAddons}
													>
														<HugeiconsIcon
															icon={Refresh01Icon}
															class="h-3.5 w-3.5 {verifyingAll ? 'animate-spin text-primary' : ''}"
														/>
														{verifyingAll ? 'Verifying…' : 'Re-verify All'}
													</Button>
												{/if}
												<Button
													variant="outline"
													size="sm"
													class="h-8 gap-1.5 text-xs font-medium cursor-pointer"
													onclick={() => (showAddAddon = true)}
												>
													+ Add Community Addon
												</Button>
											</div>
										</div>

										{#if showAddAddon}
											<div class="rounded-lg border border-border/80 bg-muted/40 p-3 space-y-2.5">
												<div class="flex items-center justify-between">
													<span class="text-xs font-semibold text-foreground">Add Streaming Addon</span>
													<button
														type="button"
														class="text-muted-foreground hover:text-foreground cursor-pointer text-xs"
														onclick={() => (showAddAddon = false)}
													>
														✕
													</button>
												</div>
												<p class="text-[11px] text-muted-foreground">
													Enter the base URL or manifest URL of a BitChord-compatible addon server (e.g. <code>http://localhost:3000</code> or <code>https://addon.example.com/manifest.json</code>).
												</p>
												<div class="flex gap-2">
													<Input
														bind:value={newAddonUrl}
														placeholder="https://..."
														class="text-xs h-8 flex-1"
														onkeydown={(e) => e.key === 'Enter' && handleAddAddon()}
													/>
													<Button
														size="sm"
														class="h-8 text-xs cursor-pointer"
														onclick={handleAddAddon}
														disabled={addingAddon || !newAddonUrl.trim()}
													>
														{addingAddon ? 'Verifying…' : 'Verify & Add'}
													</Button>
												</div>
											</div>
										{/if}

										{#if communityAddons.length === 0}
											<div class="rounded-lg border border-dashed border-border/70 p-4 text-center">
												<p class="text-xs text-muted-foreground">No community streaming addons configured.</p>
												<p class="text-[11px] text-muted-foreground/70 mt-0.5">Click "Add Community Addon" to connect a lossless audio server.</p>
											</div>
										{:else}
											<div class="space-y-1.5">
												{#each communityAddons as addon (addon.id)}
													<div class="flex items-center justify-between rounded-lg border border-border/60 bg-muted/30 px-3 py-2">
														<div class="min-w-0 pr-3">
															<div class="flex items-center gap-2">
																<p class="truncate text-xs font-semibold text-foreground">{addon.name}</p>
																<span class="rounded px-1.5 py-0.2 text-[9px] font-bold tracking-wider uppercase bg-emerald-500/15 text-emerald-400 border border-emerald-500/25">
																	LOSSLESS
																</span>
															</div>
															<p class="truncate font-mono text-[10px] text-muted-foreground/80 mt-0.5">{addon.baseUrl}</p>
														</div>
														<div class="flex items-center gap-2 shrink-0">
															{#if verifyingAddonId === addon.id}
																<span class="text-[10px] font-medium text-muted-foreground">
																	Checking…
																</span>
															{:else if addonVerifyResults[addon.id]}
																<span
																	title={addonVerifyResults[addon.id].message}
																	class="rounded-full px-2 py-0.5 text-[10px] font-medium border {addonVerifyResults[addon.id].ok
																		? 'bg-emerald-500/15 text-emerald-400 border-emerald-500/25'
																		: 'bg-destructive/15 text-destructive border-destructive/30'}"
																>
																	{addonVerifyResults[addon.id].ok ? 'Online' : 'Failed'}
																</span>
															{/if}
															<button
																type="button"
																class="cursor-pointer text-muted-foreground hover:text-foreground p-1 rounded transition-colors disabled:opacity-40"
																title="Re-verify addon connection"
																disabled={verifyingAddonId === addon.id || verifyingAll}
																onclick={() => handleReverifyAddon(addon.id)}
															>
																<HugeiconsIcon
																	icon={Refresh01Icon}
																	class="h-3.5 w-3.5 {verifyingAddonId === addon.id ? 'animate-spin text-primary' : ''}"
																/>
															</button>
															<Switch
																checked={addon.enabled}
																onCheckedChange={(val) => handleToggleAddon(addon.id, val)}
															/>
															<button
																type="button"
																class="cursor-pointer text-muted-foreground hover:text-destructive p-1 rounded transition-colors"
																title="Remove addon"
																onclick={() => handleRemoveAddon(addon.id)}
															>
																<HugeiconsIcon icon={Delete02Icon} size={14} />
															</button>
														</div>
													</div>
												{/each}
											</div>
										{/if}
									</div>
								{/if}
							</div>
						</section>

						<section class={GROUP}>
							<h3 class={LABEL}>BitChord Protocol & Resolution Order</h3>

							<div class="{CARD} p-4 text-xs text-muted-foreground space-y-2.5 leading-relaxed">
								<div class="flex items-center gap-2 text-foreground font-semibold">
									<HugeiconsIcon icon={FlashIcon} size={15} class="text-amber-500" />
									<span>Playback Quality Escalation</span>
								</div>
								<p>
									• <strong>Quality above High:</strong> When you set Audio Quality to <em>Dolby Atmos</em>, <em>Hi-Res Lossless</em>, or <em>Lossless</em>, Nocturne queries your enabled community addons first.
								</p>
								<p>
									• <strong>Resolution Cascading:</strong> If the selected high resolution is not returned by the addon for this track, the next highest available resolution is used.
								</p>
								<p>
									• <strong>Quality High or lower:</strong> When set to <em>High</em>, <em>Auto</em>, or <em>Low</em>, Nocturne streams directly through the standard YouTube Music stack.
								</p>
								<p>
									• <strong>Clean Fallback:</strong> If no addon candidate matches the song or if an addon server is unreachable, playback cleanly falls back to standard YouTube audio.
								</p>
							</div>
						</section>

					{:else if tab === 'discord'}
						<DiscordSettings {settings} />
					{:else if tab === 'scrobbling'}
						<ScrobbleSettings {settings} />
					{:else if tab === 'sync'}
						<section class={GROUP}>
							<h3 class={LABEL}>Play Anywhere (Linked Devices)</h3>

							<div class={CARD}>
								{@render row({
									title: 'Linked Devices',
									desc: 'Link your phone over the Nocturne relay to control playback and hand off music between devices.',
									below: deviceLinkPanel
								})}
							</div>
						</section>

					{:else if tab === 'performance'}
						<section class={GROUP}>
							<h3 class={LABEL}>Quick Presets</h3>

							<div class={CARD}>
								{@render row({
									title: 'Performance profiles',
									desc: 'One-click configurations to optimize Nocturne Music for your hardware.',
									below: performancePresets
								})}
							</div>
						</section>

						<section class={GROUP}>
							<h3 class={LABEL}>Background RAM Saver</h3>

							<div class={CARD}>
								<div class="px-5 py-4">
									<div class="flex items-start justify-between gap-4">
										<div class="min-w-0 space-y-1">
											<div class="flex items-center gap-2">
												<span class="text-sm font-semibold text-foreground">Ultra-Low RAM Usage</span>
												<span class="rounded-full bg-emerald-500/15 px-2 py-0.5 text-[10px] font-semibold tracking-wide text-emerald-500">
													Saves 150–350 MB
												</span>
											</div>
											<p class="text-xs leading-relaxed text-muted-foreground">
												Enables all 3 background memory optimizations while playback, Discord RPC, scrobbling, and sync stay active in Rust.
											</p>
										</div>
										<Switch checked={ramSaverMasterOn} onCheckedChange={setRamSaverMaster} />
									</div>

									<button
										type="button"
										onclick={() => (ramDetailsOpen = !ramDetailsOpen)}
										class="mt-3 flex w-full cursor-pointer items-center justify-between rounded-lg border border-border/60 bg-muted/35 px-3 py-2 text-xs font-medium text-muted-foreground transition-colors hover:bg-muted/60 hover:text-foreground"
									>
										<span>Customize RAM saving features (4)</span>
										<HugeiconsIcon
											icon={ArrowRight01Icon}
											size={14}
											class="transition-transform duration-150 {ramDetailsOpen ? 'rotate-90' : ''}"
										/>
									</button>

									{#if ramDetailsOpen}
										<div class="mt-3 space-y-3 rounded-lg border border-border/50 bg-muted/20 p-3.5">
											<div class="flex items-center justify-between gap-3">
												<div class="min-w-0">
													<div class="text-xs font-medium text-foreground">OS memory trim in tray</div>
													<p class="text-[11px] text-muted-foreground">
														Releases unused working-set RAM to the OS while hidden in tray without closing the window.
													</p>
												</div>
												<select
													value={ramUnloadTrayMode}
													onchange={(e) => setRamUnloadTrayMode((e.currentTarget as HTMLSelectElement).value as 'off' | 'balanced' | 'ultra')}
													class="h-8 shrink-0 cursor-pointer rounded-md border border-border bg-background px-2.5 text-xs text-foreground outline-none focus:border-primary"
												>
													<option value="off">Off</option>
													<option value="balanced">Balanced (on hide)</option>
													<option value="ultra">Ultra-Low (every 60s)</option>
												</select>
											</div>

											<div class="h-px bg-border/50"></div>

											<div class="flex items-center justify-between gap-3">
												<div class="min-w-0">
													<div class="text-xs font-medium text-foreground">Suspend WebView2 in background</div>
													<p class="text-[11px] text-muted-foreground">
														Sets low memory target & suspends the Chromium renderer on hide (instant resume, Windows).
													</p>
												</div>
												<Switch checked={ramWebviewSuspendOn} onCheckedChange={setRamWebviewSuspend} />
											</div>

											<div class="h-px bg-border/50"></div>

											<div class="flex items-center justify-between gap-3">
												<div class="min-w-0">
													<div class="text-xs font-medium text-foreground">Destroy UI renderer in tray</div>
													<p class="text-[11px] text-muted-foreground">
														Reclaims full WebView RAM while hidden to tray and reloads the UI on reopen (playback & queue continue uninterrupted).
													</p>
												</div>
												<Switch checked={ramDestroyTrayOn} onCheckedChange={setRamDestroyTray} />
											</div>

											<div class="h-px bg-border/50"></div>

											<div class="flex items-center justify-between gap-3">
												<div class="min-w-0">
													<div class="text-xs font-medium text-foreground">Pause background UI animations & timers</div>
													<p class="text-[11px] text-muted-foreground">
														Halts hidden lyrics animation loops and background pollers until the window is visible again.
													</p>
												</div>
												<Switch checked={ramPauseBgUiOn} onCheckedChange={setRamPauseBgUi} />
											</div>
										</div>
									{/if}
								</div>
							</div>
						</section>

						<section class={GROUP}>
							<h3 class={LABEL}>Optimization & Battery Saving</h3>

							<div class={CARD}>
								{@render row({
									title: 'Aggressive Memory Trimming (Experimental - Linux)',
									badge: 'Linux glibc',
									badgeVariant: 'warning',
									desc: 'Periodically calls malloc_trim to release unused heap pages back to the OS. Default disabled to prevent idle audio/webview thread crashes.',
									control: aggressiveTrimSwitch,
									tall: true
								})}
								{@render row({
									title: 'Experimental WebView2 Memory Flags (Windows)',
									badge: 'Restart required',
									badgeVariant: 'warning',
									desc: 'Caps Chromium JS heap (256 MB), limits renderer processes to 2, and disables GPU shader disk cache across all windows.',
									control: experimentalWebviewRamSwitch,
									tall: true
								})}
								{@render row({
									title: 'Reduce transparency & frosted blur',
									badge: 'Saves GPU & Battery',
									badgeVariant: 'saving',
									desc: 'Replaces expensive CSS backdrop-filter blurs and translucent panels with solid surfaces. Highly recommended for laptops on battery or integrated GPUs.',
									control: reduceTransparencySwitch,
									tall: true
								})}
								{@render row({
									title: 'Reduce motion & animations',
									badge: 'Saves CPU',
									badgeVariant: 'saving',
									desc: 'Disables UI transition animations, spring fly-ins, and marquee ticker scrolls for maximum responsiveness on lower-end CPUs.',
									control: reduceMotionSwitch,
									tall: true
								})}
							</div>
						</section>

						<section class={GROUP}>
							<h3 class={LABEL}>Resource Impact Settings</h3>

							<div class={CARD}>
								{@render row({
									title: 'Animated Fullscreen Background',
									badge: 'High GPU Impact',
									badgeVariant: 'performance',
									desc: 'Runs continuous WebGL domain-warping fluid shaders behind the fullscreen player. Automatically halts when paused or obscured.',
									control: animatedArtworkSwitch,
									tall: true
								})}
								{@render row({
									title: 'Play music videos',
									badge: 'High GPU & Data',
									badgeVariant: 'performance',
									desc: 'Streams and hardware-decodes high-definition video when available instead of static cover artwork.',
									control: musicVideoSwitch,
									tall: true
								})}
								{@render row({
									title: 'Glassy theme (Album art background)',
									badge: 'Moderate GPU',
									badgeVariant: 'performance',
									desc: 'Sets the entire app background to a dimmed and blurred version of the playing album art with frosted glass panels.',
									control: glassyThemeSwitch,
									tall: true
								})}
								{@render row({
									title: 'Artwork background wash',
									badge: 'Moderate GPU',
									badgeVariant: 'performance',
									desc: 'Full-window blurred cover wash in the Now Playing player view.',
									control: artworkBgSwitch,
									tall: true
								})}
								{@render row({
									title: 'Adapt colors to artwork',
									badge: 'CPU Sampling',
									badgeVariant: 'warning',
									desc: 'Reads cover image pixels on a 2D canvas to calculate dynamic palette colors on every song change.',
									control: artworkAccentSwitch,
									tall: true
								})}
							</div>
						</section>

					{:else if tab === 'contributing'}
						<div class="mb-4 flex items-center justify-between px-1">
							<p class="text-xs text-muted-foreground">
								Sync and submit community lyrics directly from Nocturne.
							</p>
							<span class="shrink-0 rounded-full border border-primary/30 bg-primary/10 px-2.5 py-0.5 text-[10px] font-medium text-primary">
								Powered by Limusic
							</span>
						</div>

						<section class={GROUP}>
							<h3 class={LABEL}>{t('limusic.account')}</h3>
							<LimusicAccountSettings />
						</section>

						<LimusicSubmissions group={GROUP} label={LABEL} />

						<section class={GROUP}>
							<h3 class={LABEL}>{t('limusic.drafts.title')}</h3>
							<div data-settings-card class={CARD}>
								<div class="flex items-center justify-between gap-4 px-4 py-3">
									<div class="min-w-0 flex-1">
										<p class="text-xs font-medium text-foreground">{t('limusic.drafts.title')}</p>
										<p class="mt-0.5 text-xs text-muted-foreground">
											{draftCount > 0
												? t('limusic.drafts.count', { count: String(draftCount) })
												: t('limusic.drafts.hint')}
										</p>
									</div>
									<Button
										variant="outline"
										size="sm"
										onclick={() => {
											draftCount = listDrafts(Object.entries(localStorage)).length;
											draftsOpen = true;
										}}
									>
										Manage
									</Button>
								</div>
							</div>
						</section>

						<section class={GROUP}>
							<h3 class={LABEL}>{t('limusic.how_title')}</h3>
							<div data-settings-card class={CARD}>
								<div class="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
									<p class="min-w-40 flex-1 text-xs text-muted-foreground">
										{t('limusic.open_editor_hint')}
									</p>
									<div class="flex items-center gap-2">
										<Button
											size="sm"
											onclick={() => {
												ui.settingsOpen = false;
												goto('/lyrics-editor');
											}}
										>
											{t('limusic.open_editor')}
										</Button>
										{#if limusic.account?.can_review}
											<Button
												size="sm"
												variant="outline"
												onclick={() => {
													ui.settingsOpen = false;
													goto('/review');
												}}
											>
												Review Queue
											</Button>
										{/if}
									</div>
								</div>
							</div>
						</section>

					{:else if tab === 'lyrics'}
						<section class={GROUP}>
							<div class="mb-3 px-1">
								<h3 class={LABEL}>Lyrics Animation Style</h3>
								<span class="text-xs text-muted-foreground">
									Current style: <strong>{LYRICS_ANIMATION_OPTIONS.find((o) => o.id === (prefs.lyricsAnimationStyle || 'am_lyrics'))?.label}</strong>
								</span>
							</div>

							<div class="{CARD} divide-y divide-border/40">
								<div class="p-3 bg-muted/20 text-xs text-muted-foreground">
									Choose your preferred lyrics visual physics, line transitions, and word sweep animation. Select <strong>OG Nocturne</strong> to return to the original classic desktop animation.
								</div>
								<div class="p-2 space-y-1">
									{#each LYRICS_ANIMATION_OPTIONS as opt (opt.id)}
										{@const selected = opt.id === (prefs.lyricsAnimationStyle || 'am_lyrics')}
										<button
											type="button"
											onclick={() => setLyricsAnimationStyle(opt.id)}
											class="flex w-full items-center justify-between gap-3 rounded-xl p-3 text-left transition-colors cursor-pointer {selected
												? 'bg-primary/15 ring-1 ring-primary/40'
												: 'hover:bg-muted/40'}"
										>
											<div class="min-w-0 flex-1">
												<div class="flex items-center gap-2">
													<span class="text-xs font-bold text-foreground">{opt.label}</span>
													{#if opt.id === 'og'}
														<span class="rounded bg-muted px-1.5 py-0.5 text-[9px] font-semibold uppercase tracking-wider text-muted-foreground">
															Classic
														</span>
													{:else if opt.id === 'am_lyrics'}
														<span class="rounded bg-primary/20 px-1.5 py-0.5 text-[9px] font-semibold uppercase tracking-wider text-primary">
															Default
														</span>
													{/if}
												</div>
												<p class="text-[11px] text-muted-foreground mt-0.5">{opt.description}</p>
											</div>
											<div class="flex items-center justify-center h-5 w-5 shrink-0 rounded-full border {selected ? 'border-primary bg-primary text-primary-foreground' : 'border-muted-foreground/30'}">
												{#if selected}
													<div class="h-2 w-2 rounded-full bg-current"></div>
												{/if}
											</div>
										</button>
									{/each}
								</div>
								<div class="p-4 space-y-4">
									<div class="flex items-center justify-between">
										<div>
											<div class="text-xs font-semibold text-foreground">Bounce & Glow</div>
											<p class="text-[11px] text-muted-foreground">Tune word lift/scale and drop-shadow glow intensity (0% disables glow).</p>
										</div>
										<button
											type="button"
											onclick={() =>
												setAppearance({ lyricsBounce: 1.0, lyricsGlow: 1.0, lyricsBounceSpeed: 1.0 })}
											class="cursor-pointer rounded-md border border-border/60 px-2.5 py-1 text-[11px] font-medium text-muted-foreground transition-colors hover:bg-muted/50 hover:text-foreground"
										>
											Reset
										</button>
									</div>
									<div class="flex items-center justify-between gap-4">
										<span class="text-xs font-medium text-foreground">Word bounce</span>
										<div class="flex items-center gap-3 w-48">
											<input
												type="range"
												class="range flex-1"
												style="--pct:{(appearance.lyricsBounce / 2.0) * 100}%"
												min="0"
												max="2"
												step="0.1"
												value={appearance.lyricsBounce}
												oninput={(e) => setAppearance({ lyricsBounce: parseFloat(e.currentTarget.value) })}
												aria-label="Lyric word bounce"
											/>
											<span class="w-10 text-right text-xs font-mono text-muted-foreground">{Math.round(appearance.lyricsBounce * 100)}%</span>
										</div>
									</div>
									<div class="flex items-center justify-between gap-4">
										<span class="text-xs font-medium text-foreground">Word glow</span>
										<div class="flex items-center gap-3 w-48">
											<input
												type="range"
												class="range flex-1"
												style="--pct:{(appearance.lyricsGlow / 2.0) * 100}%"
												min="0"
												max="2"
												step="0.1"
												value={appearance.lyricsGlow}
												oninput={(e) => setAppearance({ lyricsGlow: parseFloat(e.currentTarget.value) })}
												aria-label="Lyric word glow"
											/>
											<span class="w-10 text-right text-xs font-mono text-muted-foreground">{Math.round(appearance.lyricsGlow * 100)}%</span>
										</div>
									</div>
									<div class="flex items-center justify-between gap-4">
										<span class="text-xs font-medium text-foreground">Bounce speed</span>
										<div class="flex items-center gap-3 w-48">
											<input
												type="range"
												class="range flex-1"
												style="--pct:{((appearance.lyricsBounceSpeed - 0.5) / 2.0) * 100}%"
												min="0.5"
												max="2.5"
												step="0.1"
												value={appearance.lyricsBounceSpeed}
												oninput={(e) => setAppearance({ lyricsBounceSpeed: parseFloat(e.currentTarget.value) })}
												aria-label="Lyric bounce speed"
											/>
											<span class="w-10 text-right text-xs font-mono text-muted-foreground">{appearance.lyricsBounceSpeed.toFixed(1)}x</span>
										</div>
									</div>
								</div>
							</div>
						</section>

						<section class={GROUP}>
							<h3 class={LABEL}>Translations</h3>

							<div class={CARD}>
								<div class="px-4 py-3.5 flex items-center justify-between gap-6">
									<div class="min-w-0">
										<span class="text-sm font-medium">Hide Chinese translations on English lyrics</span>
										<p class="mt-1 max-w-prose text-xs leading-relaxed text-muted-foreground">
											Hides Chinese translation subtitles displayed under English song lyrics by providers such as Netease, QQ, Kugou, and AMLL.
										</p>
									</div>
									<div class="shrink-0">
										<Switch
											checked={prefs.hideChineseTranslationsForEnglish}
											onCheckedChange={(on) => setHideChineseTranslationsForEnglish(on)}
										/>
									</div>
								</div>
							</div>
						</section>

						<section class={GROUP}>
							<div class="mb-2 flex items-center justify-between px-1">
								<h3 class="text-[11px] font-semibold uppercase tracking-[0.08em] text-muted-foreground">
									Lyrics Providers & Priority
								</h3>
								<button
									type="button"
									onclick={resetLyricsProviders}
									class="text-[11px] font-medium text-primary hover:underline cursor-pointer"
								>
									Reset priority
								</button>
							</div>

							<div class={CARD}>
								<div class="p-3 bg-muted/20 border-b border-border/40 text-xs text-muted-foreground">
									Nocturne queries lyrics providers in order from top to bottom. Use the arrows to set your preferred priority, and toggle any source on or off.
								</div>
								{#each lyricsProviders as p, idx (p.id)}
									<div
										class="flex items-center justify-between gap-3 px-4 py-3 transition-colors hover:bg-muted/10 {p.enabled
											? ''
											: 'opacity-50'}"
									>
										<div class="flex items-center gap-3 min-w-0 flex-1">
											<span
												class="flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-muted text-[10px] font-bold text-muted-foreground"
											>
												{idx + 1}
											</span>
											<div class="min-w-0 flex-1">
												<div class="flex items-center gap-2">
													<span class="text-xs font-semibold text-foreground">{p.name}</span>
													{#if p.badge}
														<span
															class="rounded bg-primary/10 px-1.5 py-0.5 text-[9px] font-medium text-primary"
														>
															{p.badge}
														</span>
													{/if}
												</div>
												<p class="text-[11px] text-muted-foreground truncate">{p.description}</p>
												{#if p.id === 'unison'}
													<p class="mt-1 text-[10px] text-muted-foreground">
														Lyrics from Unison (<a
															href="https://unison.boidu.dev"
															target="_blank"
															rel="external noreferrer"
															class="hover:text-foreground underline underline-offset-2"
														>https://unison.boidu.dev</a>)
													</p>
												{/if}
												{#if p.id === 'amll'}
													<p class="mt-1 text-[10px] text-muted-foreground">Lyrics from AMLL TTML DB</p>
												{/if}
												{#if p.id === 'karaokemugen'}
													<p class="mt-1 text-[10px] text-muted-foreground">Lyrics from Karaoke Mugen / kara.moe</p>
												{/if}
											</div>
										</div>

										<div class="flex items-center gap-2 shrink-0">
											<!-- Move Up / Down controls -->
											<div class="flex items-center gap-0.5 mr-1">
												<button
													type="button"
													disabled={idx === 0}
													onclick={() => moveProvider(idx, -1)}
													aria-label="Move {p.name} up"
													title="Move up"
													class="flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground disabled:opacity-30 disabled:pointer-events-none cursor-pointer transition-colors"
												>
													<HugeiconsIcon icon={ArrowUp01Icon} class="h-3.5 w-3.5" />
												</button>
												<button
													type="button"
													disabled={idx === lyricsProviders.length - 1}
													onclick={() => moveProvider(idx, 1)}
													aria-label="Move {p.name} down"
													title="Move down"
													class="flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground disabled:opacity-30 disabled:pointer-events-none cursor-pointer transition-colors"
												>
													<HugeiconsIcon icon={ArrowDown01Icon} class="h-3.5 w-3.5" />
												</button>
											</div>

											<!-- Enable / Disable Switch -->
											<Switch
												checked={p.enabled}
												onCheckedChange={(on) => toggleProvider(p.id, on)}
											/>
										</div>
									</div>
								{/each}
							</div>
						</section>

						<section class={GROUP}>
							<div class="mb-4 flex items-center justify-between gap-4 px-1">
								<div>
									<h3 class="text-xs font-medium text-foreground">
										Your providers
									</h3>
									<p class="text-xs text-muted-foreground mt-0.5">
										Add external APIs with URL templates like <code>{'{title}'}</code>, <code>{'{artist}'}</code>, <code>{'{duration}'}</code>, <code>{'{videoId}'}</code>.
									</p>
								</div>
								<Button
									variant="outline"
									size="sm"
									onclick={() => (showAddCustom = !showAddCustom)}
									class="text-xs cursor-pointer"
								>
									{showAddCustom ? 'Cancel' : 'Add provider'}
								</Button>
							</div>

							{#if showAddCustom}
								<div class="mb-4 rounded-xl border border-primary/40 bg-muted/30 p-4 space-y-3">
									<h4 class="text-xs font-semibold text-foreground">New Custom Lyric Provider</h4>
									<div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
										<div>
											<!-- svelte-ignore a11y_label_has_associated_control -->
											<label for="custom-lyric-provider-name" class="text-[11px] text-muted-foreground block mb-1">Provider Name</label>
											<Input
												id="custom-lyric-provider-name"
												placeholder="e.g. My Lyrics API"
												bind:value={newCustomName}
												class="text-xs"
											/>
										</div>
										<div>
											<!-- svelte-ignore a11y_label_has_associated_control -->
											<label for="custom-lyric-provider-format" class="text-[11px] text-muted-foreground block mb-1">Response Format</label>
											<select
												id="custom-lyric-provider-format"
												bind:value={newCustomFormat}
												class="w-full h-9 rounded-md border border-border bg-background px-3 text-xs text-foreground focus:outline-none focus:ring-1 focus:ring-primary"
											>
												<option value="lrclib">LRCLIB JSON (syncedLyrics/plainLyrics)</option>
												<option value="ttml">TTML / XML (Timed Text)</option>
												<option value="lrc">Plain LRC ([00:12.34] text)</option>
												<option value="json">Generic JSON (lyrics / lines)</option>
											</select>
										</div>
									</div>
									<div>
										<!-- svelte-ignore a11y_label_has_associated_control -->
										<label for="custom-lyric-provider-url" class="text-[11px] text-muted-foreground block mb-1">
											URL Template (supports <code>{'{title}'}</code>, <code>{'{artist}'}</code>, <code>{'{duration}'}</code>, <code>{'{videoId}'}</code>)
										</label>
										<Input
											id="custom-lyric-provider-url"
											placeholder={'https://example.com/api/lyrics?title={title}&artist={artist}&duration={duration}'}
											bind:value={newCustomUrl}
											class="text-xs font-mono"
										/>
									</div>
									<div class="flex justify-end gap-2 pt-1">
										<Button variant="ghost" size="sm" onclick={() => (showAddCustom = false)}>
											Cancel
										</Button>
										<Button size="sm" onclick={addCustomProvider}>
											Save Provider
										</Button>
									</div>
								</div>
							{/if}

							<div class={CARD}>
								{#if customProviders.length === 0}
									<div class="p-4 text-center text-xs text-muted-foreground">
										No custom lyric providers configured. Click "Add provider" above to connect one.
									</div>
								{:else}
									{#each customProviders as cp (cp.id)}
										<div class="flex items-center justify-between gap-3 px-4 py-3 transition-colors hover:bg-muted/10">
											<div class="min-w-0 flex-1">
												<div class="flex items-center gap-2">
													<span class="text-xs font-semibold text-foreground">{cp.name}</span>
													<span class="rounded bg-muted px-1.5 py-0.5 text-[9px] font-mono text-muted-foreground uppercase">
														{cp.format}
													</span>
												</div>
												<p class="text-[11px] font-mono text-muted-foreground truncate mt-0.5">{cp.url}</p>
											</div>
											<div class="flex items-center gap-3 shrink-0">
												<button
													type="button"
													onclick={() => removeCustomProvider(cp.id)}
													title="Delete provider"
													class="text-muted-foreground hover:text-destructive text-xs cursor-pointer p-1 transition-colors"
												>
													<HugeiconsIcon icon={Cancel01Icon} class="h-3.5 w-3.5" />
												</button>
												<Switch
													checked={cp.enabled}
													onCheckedChange={(on) => toggleCustomProvider(cp.id, on)}
												/>
											</div>
										</div>
									{/each}
								{/if}
							</div>
						</section>

					{:else if tab === 'keybindings'}
						<div class="mb-5 flex items-center justify-between px-1">
							<div>
								<h3 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
									In-App Keybindings
								</h3>
								<p class="text-xs text-muted-foreground mt-0.5">
									Click any keybind badge to record a new key combination.
								</p>
							</div>
							<Button
								variant="outline"
								size="sm"
								class="flex items-center gap-1.5 text-xs cursor-pointer text-muted-foreground hover:text-foreground"
								onclick={resetKeybindings}
							>
								<HugeiconsIcon icon={RotateLeft01Icon} class="h-3.5 w-3.5" />
								<span>Reset to defaults</span>
							</Button>
						</div>

						{#if recordingAction}
							<div class="mb-4 rounded-xl border border-primary/40 bg-primary/10 p-3.5 animate-in fade-in-0 duration-150">
								<div class="flex items-center justify-between">
									<div class="flex items-center gap-2">
										<span class="relative flex h-2.5 w-2.5">
											<span class="animate-ping absolute inline-flex h-full w-full rounded-full bg-primary opacity-75"></span>
											<span class="relative inline-flex rounded-full h-2.5 w-2.5 bg-primary"></span>
										</span>
										<span class="text-xs font-semibold text-primary">
											Recording keybind for: {SHORTCUT_DEFINITIONS.find((d) => d.id === recordingAction)?.label}
										</span>
									</div>
									<button
										type="button"
										onclick={stopRecording}
										class="text-xs text-muted-foreground hover:text-foreground underline cursor-pointer"
									>
										Cancel (Esc)
									</button>
								</div>
								<p class="mt-1 text-[11px] text-muted-foreground">
									Press the desired key or combination (e.g. <kbd class="font-mono px-1 py-0.5 rounded border bg-background/50">Ctrl+Space</kbd>, <kbd class="font-mono px-1 py-0.5 rounded border bg-background/50">Ctrl+Alt+N</kbd>, <kbd class="font-mono px-1 py-0.5 rounded border bg-background/50">F9</kbd>).
								</p>
							</div>
						{/if}

						{#each (['Playback', 'Navigation', 'General'] as const) as groupName}
							{@const groupDefs = SHORTCUT_DEFINITIONS.filter((d) => d.group === groupName)}
							{#if groupDefs.length}
								<section class={GROUP}>
									<h3 class={LABEL}>
										{groupName}
									</h3>
									<div class={CARD}>
										{#each groupDefs as def (def.id)}
											{@const currentKey = keybindings[def.id]}
											{@const isDefault = currentKey === def.defaultKey}
											{@const isRecordingThis = recordingAction === def.id}
											<div class="flex items-center justify-between gap-4 px-4 py-3 transition-colors hover:bg-muted/10">
												<div class="min-w-0 flex-1">
													<div class="flex items-center gap-2">
														<span class="text-xs font-semibold text-foreground">{def.label}</span>
														{#if !isDefault}
															<span class="rounded bg-primary/10 px-1.5 py-0.5 text-[9px] font-medium text-primary">
																Custom
															</span>
														{/if}
													</div>
													<p class="text-[11px] text-muted-foreground truncate">{def.description}</p>
												</div>

												<div class="flex items-center gap-2 shrink-0">
													<button
														type="button"
														onclick={() => (isRecordingThis ? stopRecording() : startRecording(def.id))}
														class="group/key min-w-[5.5rem] px-2.5 py-1.5 rounded-lg border text-center font-mono text-xs font-medium transition-all cursor-pointer {isRecordingThis
															? 'border-primary bg-primary text-primary-foreground shadow-md ring-2 ring-primary/30'
															: 'border-border/80 bg-muted/40 text-foreground hover:border-primary/50 hover:bg-accent/40'}"
													>
														{#if isRecordingThis}
															<span class="animate-pulse">Press keys...</span>
														{:else}
															<span>{formatKey(currentKey)}</span>
														{/if}
													</button>
													{#if !isDefault}
														<button
															type="button"
															title="Reset to default ({formatKey(def.defaultKey)})"
															onclick={() => setKeybinding(def.id, def.defaultKey)}
															class="flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground cursor-pointer transition-colors"
														>
															<HugeiconsIcon icon={RotateLeft01Icon} class="h-3.5 w-3.5" />
														</button>
													{/if}
												</div>
											</div>
										{/each}
									</div>
								</section>
							{/if}
						{/each}

						<div class="mt-8 pt-6 border-t border-border/60">
							<div class="mb-4 px-1">
								<h3 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
									System-Wide Global Hotkeys
								</h3>
								<p class="text-xs text-muted-foreground mt-0.5">
									Control playback when Nocturne is minimized or running in the background.
								</p>
							</div>
							<GlobalHotkeysSettings />
						</div>
					{:else if tab === 'data'}
						<section class={GROUP}>
							<h3 class={LABEL}>Automatic Backups</h3>
							<AutomaticBackupSettings />
						</section>

						<section class={GROUP}>
							<h3 class={LABEL}>Network</h3>

							<div class={CARD}>
								{@render row({
									title: 'Proxy',
									desc: 'HTTP/SOCKS proxy for all YouTube traffic. Takes effect on restart.',
									below: proxyForm
								})}
							</div>
						</section>

						<section class={GROUP}>
							<h3 class={LABEL}>Storage & Cache Management</h3>

							<div class={CARD}>
								{@render row({
									title: 'Cache Usage',
									desc: cacheStats
										? `Currently using ${formatBytes(cacheStats.total_bytes)} of storage.`
										: 'Calculating storage usage...',
									control: clearButton,
									below: cacheStatsBreakdown
								})}
								{@render row({
									title: 'Cache storage limit',
									desc: 'Nocturne automatically prunes oldest audio chunks when the cache exceeds this limit.',
									control: cacheLimitSelector
								})}
							</div>
						</section>

					{:else if tab === 'about'}
						<div
							class="mb-7 rounded-xl border border-border/60 bg-gradient-to-br from-primary/10 via-card/75 to-card/45 backdrop-blur-md px-4 py-4"
						>
							<div class="flex items-center gap-2">
								<span class="font-heading text-lg font-bold">Nocturne Music</span>
								{#if version}
									<span
										class="rounded-full bg-primary/12 px-2 py-0.5 text-[11px] font-semibold text-primary"
									>
										v{version}
									</span>
								{/if}
							</div>
							<p class="mt-1.5 max-w-prose text-xs leading-relaxed text-muted-foreground">
								A cross-platform desktop YouTube Music client. Ad-free playback straight from
								YouTube's private API, with your real library and OS media keys.
							</p>
						</div>

						<section class={GROUP}>
							<h3 class={LABEL}>Updates</h3>

							<div class={CARD}>
								{@render row({
									title: 'Updates',
									desc: updateState.available && !updateState.canInstall
										? `Version ${updateState.available.version} is available. This build was installed by a package manager, so update it the same way.`
										: updateState.available
											? `Version ${updateState.available.version} is available.`
											: 'Check GitHub for a newer release.',
									control: updateButton,
									below: updateResult && !updateState.available ? updateAlert : undefined
								})}
								{@render row({
									title: 'Tell me about new versions',
									desc: 'Check on launch and show a banner when a newer version is out. Off means no check and no banner, so use the button above to look.',
									control: bannerSwitch,
									tall: true
								})}
							</div>
						</section>

						<section class={GROUP}>
							<h3 class={LABEL}>Diagnostics</h3>

							<div class={CARD}>
								{@render row({
									title: 'App logs',
									desc: appLogsPath
										? `Showing latest 400 lines from ${appLogsPath}`
										: 'View or copy recent runtime logs to troubleshoot issues.',
									control: appLogsControls,
									below: appLogsOpen ? appLogsViewer : undefined
								})}
							</div>
						</section>

						<section class={GROUP}>
							<h3 class={LABEL}>What's new</h3>

							<div class={CARD}>
								{@render row({
									title: 'Release notes',
									desc: 'What changed in this version and the ones before it.',
									below: changelog
								})}
							</div>
						</section>
					{/if}
				</div>
			</div>
		</div>
	</Dialog.Content>
</Dialog.Root>

<!-- Controls. Split out so the rows above read as a list of settings rather than a wall of markup. -->
{#snippet historySwitch()}<Switch checked={historyOn} onCheckedChange={setHistory} />{/snippet}
{#snippet onRepeatLimitSelector()}
	<Select.Root
		type="single"
		value={String(prefs.onRepeatLimit || 50)}
		onValueChange={(val) => {
			const n = parseInt(val, 10);
			if (n > 0) setOnRepeatLimit(n);
		}}
	>
		<Select.Trigger class="h-8 w-28 text-xs bg-muted/40" aria-label="On repeat song limit">
			{prefs.onRepeatLimit || 50} songs
		</Select.Trigger>
		<Select.Content class="max-h-56">
			<Select.Group>
				{#each [20, 30, 40, 50, 75, 100, 150, 200] as lim}
					<Select.Item value={String(lim)} label="{lim} songs" class="text-xs">{lim} songs</Select.Item>
				{/each}
			</Select.Group>
		</Select.Content>
	</Select.Root>
{/snippet}
{#snippet crossfadeSlider()}
	<div class="flex items-center gap-3 w-48">
		<input
			type="range"
			min={0}
			max={12}
			step={1}
			value={crossfadeSecs}
			oninput={(e) => setCrossfade(Number((e.currentTarget as HTMLInputElement).value))}
			class="flex-1"
		/>
		<span class="w-8 text-right font-mono text-xs text-muted-foreground">{crossfadeSecs === 0 ? 'Off' : `${crossfadeSecs}s`}</span>
	</div>
{/snippet}
{#snippet automixSwitch()}
	<Switch checked={automixOn} onCheckedChange={(val) => setAutomix(val)} />
{/snippet}
{#snippet eqSwitch()}
	<Switch checked={eqEnabled} onCheckedChange={(val) => toggleEqualizer(val)} />
{/snippet}
{#snippet homeInSidebarSwitch()}
	<Switch checked={prefs.homeInSidebar} onCheckedChange={setHomeInSidebar} />
{/snippet}
{#snippet floatingPanelsConfig()}
	<div class="mt-2 grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-2 rounded-xl border border-border/60 bg-muted/35 dark:bg-muted/20 p-3 backdrop-blur-md text-xs">
		<label class="flex items-center justify-between gap-2 p-2.5 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<div>
				<span class="font-medium text-foreground/90 block">Top bar</span>
				<span class="text-[10px] text-muted-foreground block">Window titlebar</span>
			</div>
			<input
				type="checkbox"
				checked={prefs.floatingTopBar}
				onchange={(e) => setFloatingTopBar(e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2.5 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<div>
				<span class="font-medium text-foreground/90 block">Left sidebar</span>
				<span class="text-[10px] text-muted-foreground block">Navigation rail</span>
			</div>
			<input
				type="checkbox"
				checked={prefs.floatingSidebarLeft}
				onchange={(e) => setFloatingSidebarLeft(e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2.5 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<div>
				<span class="font-medium text-foreground/90 block">Right sidebar</span>
				<span class="text-[10px] text-muted-foreground block">Info, queue & lyrics</span>
			</div>
			<input
				type="checkbox"
				checked={prefs.floatingSidebarRight}
				onchange={(e) => setFloatingSidebarRight(e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2.5 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<div>
				<span class="font-medium text-foreground/90 block">Bottom player bar</span>
				<span class="text-[10px] text-muted-foreground block">Playback controls</span>
			</div>
			<input
				type="checkbox"
				checked={prefs.floatingPlayerBar}
				onchange={(e) => setFloatingPlayerBar(e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
	</div>
{/snippet}
{#snippet titlebarIconsConfig()}
	<div class="mt-2 grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-2 rounded-xl border border-border/60 bg-muted/35 dark:bg-muted/20 p-3 backdrop-blur-md text-xs">
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Navigation (Back/Fwd)</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.titlebar.navigation}
				onchange={(e) => setVisibleIcon('titlebar', 'navigation', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Search bar</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.titlebar.search}
				onchange={(e) => setVisibleIcon('titlebar', 'search', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Open link</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.titlebar.openLink}
				onchange={(e) => setVisibleIcon('titlebar', 'openLink', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Listen Together</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.titlebar.listenTogether}
				onchange={(e) => setVisibleIcon('titlebar', 'listenTogether', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Discord presence</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.titlebar.discord}
				onchange={(e) => setVisibleIcon('titlebar', 'discord', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Last.fm scrobbler</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.titlebar.lastfm}
				onchange={(e) => setVisibleIcon('titlebar', 'lastfm', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Mini player</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.titlebar.miniPlayer}
				onchange={(e) => setVisibleIcon('titlebar', 'miniPlayer', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Fullscreen</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.titlebar.fullscreen}
				onchange={(e) => setVisibleIcon('titlebar', 'fullscreen', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Theme mode</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.titlebar.mode}
				onchange={(e) => setVisibleIcon('titlebar', 'mode', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Settings</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.titlebar.settings}
				onchange={(e) => setVisibleIcon('titlebar', 'settings', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
	</div>
{/snippet}
{#snippet playerbarIconsConfig()}
	<div class="mt-2 grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-5 gap-2 rounded-xl border border-border/60 bg-muted/35 dark:bg-muted/20 p-3 backdrop-blur-md text-xs">
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Favourite / Like</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.playerbar.like}
				onchange={(e) => setVisibleIcon('playerbar', 'like', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Shuffle</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.playerbar.shuffle}
				onchange={(e) => setVisibleIcon('playerbar', 'shuffle', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Repeat</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.playerbar.repeat}
				onchange={(e) => setVisibleIcon('playerbar', 'repeat', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Volume slider</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.playerbar.volume}
				onchange={(e) => setVisibleIcon('playerbar', 'volume', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Now Playing info</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.playerbar.info}
				onchange={(e) => setVisibleIcon('playerbar', 'info', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Mini player</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.playerbar.miniPlayer}
				onchange={(e) => setVisibleIcon('playerbar', 'miniPlayer', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Lyrics view</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.playerbar.lyrics}
				onchange={(e) => setVisibleIcon('playerbar', 'lyrics', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Queue panel</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.playerbar.queue}
				onchange={(e) => setVisibleIcon('playerbar', 'queue', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Devices / Cast</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.playerbar.devices}
				onchange={(e) => setVisibleIcon('playerbar', 'devices', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
		<label class="flex items-center justify-between gap-2 p-2 rounded-lg bg-card/60 dark:bg-card/40 border border-border/40 cursor-pointer hover:bg-card/80 transition-colors">
			<span class="font-medium text-foreground/90">Open player</span>
			<input
				type="checkbox"
				checked={prefs.visibleIcons.playerbar.fullscreen}
				onchange={(e) => setVisibleIcon('playerbar', 'fullscreen', e.currentTarget.checked)}
				class="h-4 w-4 rounded border-border/80 accent-primary cursor-pointer transition-colors"
			/>
		</label>
	</div>
{/snippet}
{#snippet lastfmButton()}
	{#if lastfmConnected}
		<Button size="sm" variant="outline" onclick={disconnectLastfm}>Disconnect</Button>
	{:else}
		<Button size="sm" onclick={connectLastfm} disabled={lastfmConnecting}>
			{lastfmConnecting ? 'Connecting…' : 'Connect Last.fm'}
		</Button>
	{/if}
{/snippet}
{#snippet deviceLinkPanel()}
	<div class="mt-2.5 space-y-3 rounded-xl border border-border/60 bg-muted/35 dark:bg-muted/20 p-3.5 backdrop-blur-md">
		<div class="flex items-center justify-between gap-2">
			<div>
				<span class="text-xs font-semibold text-foreground">{link.selfName || 'Nocturne Desktop'}</span>
				<p class="text-[11px] text-muted-foreground">
					{#if link.status === 'connected'}
						Connected to relay • Ready for Play Anywhere
					{:else if link.status === 'connecting'}
						Connecting to relay…
					{:else if link.status === 'unreachable'}
						Could not reach the relay server
					{:else if link.status === 'unsupported'}
						This relay server does not support device linking
					{:else}
						Generate a 6-character code and enter it in Nocturne Mobile → Settings → Linked devices.
					{/if}
				</p>
			</div>
			<Button size="sm" variant="secondary" onclick={startDeviceLinkPairing} class="cursor-pointer shrink-0">
				{link.pairing ? 'New code' : 'Link a phone'}
			</Button>
		</div>

		{#if link.pairing}
			<div class="flex items-center justify-between gap-3 rounded-lg border border-primary/40 bg-primary/10 px-3.5 py-3">
				<div class="flex items-center gap-3.5">
					{#if pairQrDataUrl}
						<img
							src={pairQrDataUrl}
							alt="Scan with phone camera to link"
							class="h-24 w-24 rounded-md bg-white p-1 shrink-0"
						/>
					{/if}
					<div class="space-y-1">
						<button
							type="button"
							onclick={() => link.pairing && copyPairCode(link.pairing.code)}
							title="Click to copy pairing code"
							class="inline-flex cursor-pointer items-center gap-2 rounded-md border border-primary/30 bg-background/80 px-2.5 py-1 font-mono text-xl font-bold tracking-[0.22em] text-foreground transition-colors hover:border-primary/70 hover:bg-background"
						>
							{link.pairing.code.slice(0, 3)} {link.pairing.code.slice(3)}
						</button>
						<div class="text-[11px] text-muted-foreground">Scan QR with your phone camera, or click the code to copy and enter it in Linked devices</div>
					</div>
				</div>
				<div class="flex flex-col items-end gap-1.5 shrink-0">
					<Button size="sm" variant="secondary" onclick={() => link.pairing && copyPairCode(link.pairing.code)} class="cursor-pointer gap-1.5">
						{#if pairCodeCopied}
							<HugeiconsIcon icon={Tick02Icon} class="h-3.5 w-3.5" />
							Copied!
						{:else}
							Copy code
						{/if}
					</Button>
					<Button size="sm" variant="ghost" onclick={() => api.linkCancelPairing()} class="cursor-pointer text-xs text-muted-foreground">
						Cancel
					</Button>
				</div>
			</div>
		{/if}

		{#if link.error}
			<p class="text-xs text-destructive">{link.error}</p>
		{/if}

		<!-- Join an existing Play Anywhere group by entering a code from a phone or another PC -->
		<div class="rounded-lg border border-border/60 bg-muted/30 dark:bg-muted/15 px-3.5 py-3 space-y-2">
			<div class="text-xs font-semibold text-foreground">Join an existing Play Anywhere group</div>
			<p class="text-[11px] text-muted-foreground">
				Already have linked devices? Generate a 6-character code on your phone or other PC and enter it here.
			</p>
			<div class="flex items-center gap-2">
				<Input
					bind:value={joinLinkCode}
					placeholder="e.g. ABC123"
					maxlength={8}
					class="h-8 font-mono uppercase tracking-[0.2em] text-xs"
					onkeydown={(e) => {
						if (e.key === 'Enter') void joinExistingDeviceLink();
					}}
				/>
				<Button
					size="sm"
					variant="secondary"
					disabled={joiningLink || joinLinkCode.replace(/[^a-zA-Z0-9]/g, '').length !== 6}
					onclick={joinExistingDeviceLink}
					class="h-8 shrink-0 cursor-pointer"
				>
					{joiningLink ? 'Joining…' : 'Join'}
				</Button>
			</div>
		</div>

		{#if link.devices.length > 0}
			<div class="space-y-1.5 pt-1">
				<span class="text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">Linked Devices</span>
				{#each link.devices as dev (dev.id)}
					<div class="flex items-center justify-between rounded-lg border border-border/60 bg-muted/40 dark:bg-muted/20 px-3 py-2 text-xs">
						<div class="flex items-center gap-2 min-w-0">
							<HugeiconsIcon icon={SmartPhone01Icon} class="h-3.5 w-3.5 text-primary shrink-0" />
							<span class="font-medium text-foreground truncate">{dev.name}</span>
							<span class="text-[10px] {dev.online ? 'text-emerald-500' : 'text-muted-foreground'}">
								{dev.playing ? 'Playing' : dev.online ? 'Online' : 'Offline'}
							</span>
						</div>
						<div class="flex items-center gap-1.5 shrink-0">
							{#if dev.online || dev.playing}
								<Button
									size="sm"
									variant="ghost"
									onclick={() => (dev.playing ? api.linkContinueHere() : api.linkPlayOn(dev.id))}
									class="h-6 px-2 text-[11px] cursor-pointer"
								>
									{dev.playing ? 'Continue here' : 'Play on'}
								</Button>
							{/if}
							<button
								type="button"
								class="cursor-pointer text-muted-foreground hover:text-destructive p-1 transition-colors"
								onclick={() => unlinkPeer(dev.id)}
								title="Unlink device"
							>
								<HugeiconsIcon icon={Delete02Icon} class="h-3.5 w-3.5" />
							</button>
						</div>
					</div>
				{/each}
			</div>
		{/if}

		{#if link.status !== 'off'}
			<div class="flex justify-end pt-1">
				<Button size="sm" variant="ghost" onclick={forgetDeviceLink} class="text-xs text-muted-foreground hover:text-destructive cursor-pointer">
					Unlink this desktop
				</Button>
			</div>
		{/if}
	</div>
{/snippet}
{#snippet traySwitch()}<Switch checked={trayOn} onCheckedChange={setTray} />{/snippet}
{#snippet autostartSwitch()}<Switch checked={autostartOn} onCheckedChange={setAutostart} />{/snippet}
{#snippet startMinimizedSwitch()}<Switch checked={startMinimizedOn} onCheckedChange={setStartMinimized} />{/snippet}
{#snippet trackNotificationsSwitch()}<Switch checked={trackNotificationsOn} onCheckedChange={setTrackNotifications} />{/snippet}
{#snippet autoplaySwitch()}<Switch checked={autoplayOn} onCheckedChange={setAutoplay} />{/snippet}
{#snippet resumePlaybackOnStartupSwitch()}<Switch checked={resumePlaybackOnStartupOn} onCheckedChange={setResumePlaybackOnStartup} />{/snippet}
{#snippet normalizeSwitch()}<Switch checked={normalizeOn} onCheckedChange={setNormalize} />{/snippet}
{#snippet bitPerfectSwitch()}<Switch checked={bitPerfectOn} onCheckedChange={setBitPerfect} />{/snippet}
{#snippet logoStyleSelector()}
	<div class="inline-flex items-center gap-1 rounded-lg border border-border/60 bg-muted/40 p-1">
		<button
			type="button"
			onclick={() => setAppearance({ logoStyle: 'classic' })}
			class="inline-flex cursor-pointer items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium transition-colors {appearance.logoStyle === 'classic'
				? 'bg-background text-foreground shadow-xs'
				: 'text-muted-foreground hover:text-foreground'}"
		>
			<NocturneLogo variant="classic" class="h-4 w-4" />
			<span>Classic</span>
		</button>
		<button
			type="button"
			onclick={() => setAppearance({ logoStyle: 'monochrome' })}
			class="inline-flex cursor-pointer items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium transition-colors {appearance.logoStyle === 'monochrome'
				? 'bg-background text-foreground shadow-xs'
				: 'text-muted-foreground hover:text-foreground'}"
		>
			<NocturneLogo variant="monochrome" class="h-4 w-4" />
			<span>Monochrome</span>
		</button>
	</div>
{/snippet}
{#snippet showAudioQualitySwitch()}<Switch checked={prefs.showAudioQuality} onCheckedChange={setShowAudioQuality} />{/snippet}
{#snippet seekbarStyleSelector()}
	<div class="mt-2.5 grid grid-cols-1 sm:grid-cols-2 gap-3 w-full">
		<!-- Classic Progress Bar Option -->
		<button
			type="button"
			onclick={() => setWaveformSeekbar(false)}
			class="group/opt relative flex flex-col rounded-xl border p-3.5 text-left transition-all cursor-pointer {
				!prefs.waveformSeekbar
					? 'border-primary/80 bg-primary/10 shadow-sm ring-1 ring-primary/40'
					: 'border-border/60 bg-muted/20 hover:border-border hover:bg-muted/40'
			}"
		>
			<div class="flex items-center justify-between mb-1.5">
				<div class="flex items-center gap-2">
					<span class="text-xs font-bold text-foreground">Classic Progress Line</span>
					{#if !prefs.waveformSeekbar}
						<span class="rounded-full bg-primary/20 px-1.5 py-0.2 text-[9px] font-bold text-primary">Active</span>
					{/if}
				</div>
				<div class="flex h-4 w-4 items-center justify-center rounded-full border {!prefs.waveformSeekbar ? 'border-primary bg-primary text-primary-foreground' : 'border-muted-foreground/40'}">
					{#if !prefs.waveformSeekbar}
						<svg class="h-2.5 w-2.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3.5">
							<polyline points="20 6 9 17 4 12"></polyline>
						</svg>
					{/if}
				</div>
			</div>
			<p class="text-[11px] text-muted-foreground mb-3 leading-relaxed">
				Clean minimalist track bar with smooth hover scrubbing and time badges.
			</p>

			<!-- Visual Preview of Classic Seekbar -->
			<div class="mt-auto rounded-lg border border-border/50 bg-card/70 p-3">
				<div class="flex items-center justify-between text-[10px] font-mono text-muted-foreground/70 mb-2">
					<span>1:42</span>
					<span>3:50</span>
				</div>
				<div class="relative flex items-center h-4 w-full">
					<div class="h-1.5 w-full rounded-full bg-muted/80 overflow-hidden">
						<div class="h-full w-[45%] rounded-full bg-primary"></div>
					</div>
					<!-- Thumb dot -->
					<div class="absolute left-[45%] -translate-x-1/2 h-3.5 w-3.5 rounded-full bg-primary shadow ring-2 ring-background"></div>
				</div>
			</div>
		</button>

		<!-- Waveform Seekbar Option -->
		<button
			type="button"
			onclick={() => setWaveformSeekbar(true)}
			class="group/opt relative flex flex-col rounded-xl border p-3.5 text-left transition-all cursor-pointer {
				prefs.waveformSeekbar
					? 'border-primary/80 bg-primary/10 shadow-sm ring-1 ring-primary/40'
					: 'border-border/60 bg-muted/20 hover:border-border hover:bg-muted/40'
			}"
		>
			<div class="flex items-center justify-between mb-1.5">
				<div class="flex items-center gap-2">
					<span class="text-xs font-bold text-foreground">Interactive Waveform</span>
					{#if prefs.waveformSeekbar}
						<span class="rounded-full bg-primary/20 px-1.5 py-0.2 text-[9px] font-bold text-primary">Active</span>
					{/if}
				</div>
				<div class="flex h-4 w-4 items-center justify-center rounded-full border {prefs.waveformSeekbar ? 'border-primary bg-primary text-primary-foreground' : 'border-muted-foreground/40'}">
					{#if prefs.waveformSeekbar}
						<svg class="h-2.5 w-2.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3.5">
							<polyline points="20 6 9 17 4 12"></polyline>
						</svg>
					{/if}
				</div>
			</div>
			<p class="text-[11px] text-muted-foreground mb-3 leading-relaxed">
				Dynamic audio soundwave bars reflecting audio amplitudes and beat peaks.
			</p>

			<!-- Visual Preview of Waveform Seekbar -->
			<div class="mt-auto rounded-lg border border-border/50 bg-card/70 p-3">
				<div class="flex items-center justify-between text-[10px] font-mono text-muted-foreground/70 mb-2">
					<span>1:42</span>
					<span>3:50</span>
				</div>
				<div class="flex h-5 w-full items-center gap-[2.5px]">
					{#each [25, 40, 65, 45, 80, 95, 50, 85, 100, 70, 90, 55, 75, 95, 65, 45, 85, 60, 35, 75, 90, 70, 50, 85, 65, 40, 55, 80, 45, 30] as heightPct, i}
						{@const isPast = i < 13}
						<div
							class="flex-1 rounded-full transition-all {isPast ? 'bg-primary' : 'bg-muted-foreground/30'}"
							style="height: {heightPct}%;"
						></div>
					{/each}
				</div>
			</div>
		</button>
	</div>
{/snippet}
{#snippet waveformSeekbarSwitch()}<Switch checked={prefs.waveformSeekbar} onCheckedChange={setWaveformSeekbar} />{/snippet}
{#snippet modePicker()}
	<div class="inline-flex rounded-lg bg-muted/60 p-0.5 border border-border/60">
		{#each MODES as m (m.id)}
			<button
				type="button"
				onclick={() => {
					setMode(m.id);
					pushLook(true);
				}}
				aria-pressed={userPrefersMode.current === m.id}
				class="flex cursor-pointer items-center gap-1.5 rounded-md px-2.5 py-1.5 text-xs font-medium transition-colors {userPrefersMode.current ===
				m.id
					? 'bg-background text-foreground shadow-xs'
					: 'text-muted-foreground hover:text-foreground'}"
			>
				<HugeiconsIcon icon={m.icon} size={14} strokeWidth={2} />
				{m.label}
			</button>
		{/each}
	</div>
{/snippet}
{#snippet appLayoutSelector()}
	<div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
		{#each APP_LAYOUT_PRESETS as preset (preset.id)}
			{@const isSelected = prefs.appLayout === preset.id}
			<button
				type="button"
				onclick={() => {
					setAppLayout(preset.id);
					toast.success(`Switched to ${preset.name} layout`);
				}}
				class="group relative flex flex-col items-start p-3.5 rounded-xl border text-left transition-all cursor-pointer {isSelected
					? 'border-primary bg-primary/10 shadow-sm ring-1 ring-primary/40'
					: 'border-border/60 bg-muted/20 hover:border-border hover:bg-muted/40'}"
			>
				<div class="flex items-center justify-between w-full mb-2.5">
					<div class="flex items-center justify-center size-9 rounded-lg border border-border/50 {isSelected ? 'bg-primary/20 text-primary' : 'bg-card text-foreground group-hover:scale-105 transition-transform'}">
						{#if preset.id === 'default'}
							<NocturneIcon class="size-5" />
						{:else if preset.id === 'applemusic'}
							<AppleIcon class="size-5 text-rose-500" />
						{/if}
					</div>
					{#if isSelected}
						<span class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[10px] font-bold tracking-wide uppercase bg-primary text-primary-foreground">
							<HugeiconsIcon icon={Tick02Icon} size={11} strokeWidth={2.8} />
							Active
						</span>
					{:else}
						<span class="text-[10px] text-muted-foreground/70 uppercase tracking-wider font-medium">
							{preset.badge}
						</span>
					{/if}
				</div>

				<h4 class="text-xs font-semibold text-foreground tracking-tight flex items-center gap-1.5">
					{preset.name}
				</h4>
				<span class="text-[11px] font-medium text-primary/80 mb-1">{preset.subtitle}</span>
				<p class="text-[11px] leading-relaxed text-muted-foreground mt-0.5">
					{preset.description}
				</p>
			</button>
		{/each}
	</div>
{/snippet}
{#snippet fullscreenLayoutSelector()}
	<div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
		{#each FULLSCREEN_LAYOUT_PRESETS as preset (preset.id)}
			{@const isSelected = prefs.fullscreenLayout === preset.id}
			<button
				type="button"
				onclick={() => {
					setFullscreenLayout(preset.id);
					toast.success(`Switched fullscreen layout to ${preset.name}`);
				}}
				class="group relative flex flex-col items-start p-3.5 rounded-xl border text-left transition-all cursor-pointer {isSelected
					? 'border-primary bg-primary/10 shadow-sm ring-1 ring-primary/40'
					: 'border-border/60 bg-muted/20 hover:border-border hover:bg-muted/40'}"
			>
				<div class="flex items-center justify-between w-full mb-2.5">
					<div class="flex items-center justify-center size-9 rounded-lg border border-border/50 {isSelected ? 'bg-primary/20 text-primary' : 'bg-card text-foreground group-hover:scale-105 transition-transform'}">
						{#if preset.id === 'nocturne'}
							<NocturneIcon class="size-5" />
						{:else if preset.id === 'spotify'}
							<SpotifyIcon class="size-5 text-emerald-500" />
						{/if}
					</div>
					{#if isSelected}
						<span class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[10px] font-bold tracking-wide uppercase bg-primary text-primary-foreground">
							<HugeiconsIcon icon={Tick02Icon} size={11} strokeWidth={2.8} />
							Active
						</span>
					{:else}
						<span class="text-[10px] text-muted-foreground/70 uppercase tracking-wider font-medium">
							{preset.badge}
						</span>
					{/if}
				</div>

				<h4 class="text-xs font-semibold text-foreground tracking-tight flex items-center gap-1.5">
					{preset.name}
				</h4>
				<span class="text-[11px] font-medium text-primary/80 mb-1">{preset.subtitle}</span>
				<p class="text-[11px] leading-relaxed text-muted-foreground mt-0.5">
					{preset.description}
				</p>
			</button>
		{/each}
	</div>
{/snippet}
{#snippet themeBoxes()}
	<div class="flex flex-wrap gap-2" role="group" aria-label="Theme presets">
		{#each THEMES as th (th.id)}
			<button
				type="button"
				onclick={() => applyTheme(th.id)}
				onmouseenter={() => (hoveredTheme = th.id)}
				onmouseleave={() => (hoveredTheme = null)}
				aria-pressed={theme.id === th.id}
				class="theme-{th.id} {isDark
					? 'dark'
					: ''} flex cursor-pointer items-center gap-2 rounded-full border py-1.5 pr-3.5 pl-2 text-sm transition-all {theme.id ===
				th.id
					? 'border-primary bg-primary/15 text-foreground font-medium ring-1 ring-primary/40 shadow-xs'
					: 'border-border/60 bg-muted/20 text-muted-foreground hover:bg-muted/50 hover:text-foreground'}"
			>
				<span
					class="size-4 shrink-0 rounded-full bg-[linear-gradient(135deg,var(--background)_50%,var(--primary)_50%)] ring-1 ring-foreground/20"
				></span>
				{th.label}
			</button>
		{/each}
	</div>
{/snippet}
{#snippet pcAudioRecognitionSwitch()}<Switch checked={prefs.pcAudioRecognition} onCheckedChange={setPcAudioRecognition} />{/snippet}
{#snippet dupSwitch()}<Switch
		checked={preventDuplicatesOn}
		onCheckedChange={setPreventDuplicates}
	/>{/snippet}
{#snippet autoPauseSwitch()}<Switch
		checked={autoPauseOn}
		onCheckedChange={setAutoPause}
	/>{/snippet}
{#snippet filterExplicitSwitch()}<Switch
		checked={filterExplicitOn}
		onCheckedChange={setFilterExplicit}
	/>{/snippet}
{#snippet musicVideoSwitch()}<Switch checked={musicVideosOn} onCheckedChange={setMusicVideos} />{/snippet}
{#snippet videoQualityPicker()}
	<select
		value={prefs.videoQuality}
		onchange={(e) => setVideoQuality(e.currentTarget.value as typeof prefs.videoQuality)}
		aria-label="Video quality"
		class="rounded-lg border border-border/70 bg-background/70 px-2.5 py-1 text-xs text-foreground focus:border-primary focus:outline-none"
	>
		{#each VIDEO_QUALITY_OPTIONS as opt (opt.id)}
			<option value={opt.id}>{opt.label}</option>
		{/each}
	</select>
{/snippet}
{#snippet animatedArtworkSwitch()}<Switch checked={animatedArtworkOn} onCheckedChange={setAnimatedArtwork} />{/snippet}
{#snippet beatReactiveBgSwitch()}<Switch checked={prefs.beatReactiveBg} onCheckedChange={setBeatReactiveBg} />{/snippet}
{#snippet animatedAlbumArtSwitch()}<Switch checked={prefs.animatedAlbumArt} onCheckedChange={setAnimatedAlbumArt} />{/snippet}
{#snippet hideVideoSwitch()}<Switch checked={hideVideosOn} onCheckedChange={setHideVideos} />{/snippet}
{#snippet boiduSwitch()}<Switch checked={boiduOn} onCheckedChange={setBoidu} />{/snippet}
{#snippet bannerSwitch()}<Switch checked={updateBannerOn} onCheckedChange={setUpdateBanner} />{/snippet}
{#snippet openPlayerSwitch()}<Switch
		checked={appearance.openPlayerOnPlay}
		onCheckedChange={(on) => setAppearance({ openPlayerOnPlay: on })}
	/>{/snippet}
{#snippet tabbedSwitch()}<Switch
		checked={appearance.tabbedPlayer}
		onCheckedChange={(on) => setAppearance({ tabbedPlayer: on })}
	/>{/snippet}
{#snippet artworkBgSwitch()}<Switch
		checked={appearance.artworkBackground}
		onCheckedChange={(on) => setAppearance({ artworkBackground: on })}
	/>{/snippet}
{#snippet artworkAccentSwitch()}<Switch
		checked={appearance.artworkAccent}
		onCheckedChange={(on) => setAppearance({ artworkAccent: on })}
	/>{/snippet}
{#snippet reduceTransparencySwitch()}<Switch
		checked={appearance.reduceTransparency}
		onCheckedChange={(on) => setAppearance({ reduceTransparency: on })}
	/>{/snippet}
{#snippet experimentalWebviewRamSwitch()}<Switch
		checked={experimentalWebviewRam}
		onCheckedChange={async (on) => {
			experimentalWebviewRam = on;
			try {
				await api.setWebviewRamFlags(on);
				toast(on ? 'Experimental WebView2 RAM flags enabled. Restart Nocturne to apply.' : 'Experimental WebView2 RAM flags disabled. Restart Nocturne to apply.');
			} catch {
				experimentalWebviewRam = !on;
				toast.error('Failed to update WebView2 flags.');
			}
		}}
	/>{/snippet}
{#snippet aggressiveTrimSwitch()}<Switch
		checked={settings.aggressive_memory_trimming === 'true'}
		onCheckedChange={async (on) => {
			settings.aggressive_memory_trimming = on ? 'true' : 'false';
			await api.setSetting('aggressive_memory_trimming', settings.aggressive_memory_trimming);
			if (on) {
				toast('Aggressive memory trimming enabled. Note: May cause random crashes on some Linux distributions while idle.');
			} else {
				toast.info('Aggressive memory trimming disabled.');
			}
		}}
	/>{/snippet}
{#snippet reduceMotionSwitch()}<Switch
		checked={appearance.reduceMotion}
		onCheckedChange={(on) => setAppearance({ reduceMotion: on })}
	/>{/snippet}
{#snippet performancePresets()}
	<div class="flex flex-wrap gap-2 pt-1">
		<Button variant="outline" size="sm" onclick={applyMaxPerformance} class="text-xs cursor-pointer">
			<HugeiconsIcon icon={FlashIcon} class="mr-1.5 h-3.5 w-3.5 text-amber-500" />
			Maximum Performance
		</Button>
		<Button variant="outline" size="sm" onclick={applyBalanced} class="text-xs cursor-pointer">
			<HugeiconsIcon icon={ComputerIcon} class="mr-1.5 h-3.5 w-3.5 text-sky-500" />
			Balanced (Default)
		</Button>
		<Button variant="outline" size="sm" onclick={applyHighQuality} class="text-xs cursor-pointer">
			<HugeiconsIcon icon={PaintBoardIcon} class="mr-1.5 h-3.5 w-3.5 text-primary" />
			High Quality
		</Button>
	</div>
{/snippet}
{#snippet glassyThemeSwitch()}<Switch
		checked={theme.id === 'glassy'}
		onCheckedChange={(on) => toggleGlassyTheme(on)}
	/>{/snippet}

{#snippet glassyWarpSlider()}
	<div class="flex items-center gap-3 w-48">
		<input
			type="range"
			class="range flex-1"
			style="--pct:{((appearance.glassyWarp) / 3.0) * 100}%"
			min="0"
			max="3.0"
			step="0.1"
			value={appearance.glassyWarp}
			oninput={(e) => setAppearance({ glassyWarp: parseFloat(e.currentTarget.value) })}
			aria-label="Glassy warping intensity"
		/>
		<span class="w-10 text-right text-xs font-mono text-muted-foreground">{appearance.glassyWarp.toFixed(1)}x</span>
	</div>
{/snippet}

{#snippet glassySpeedSlider()}
	<div class="flex items-center gap-3 w-48">
		<input
			type="range"
			class="range flex-1"
			style="--pct:{((appearance.glassySpeed - 0.1) / 2.9) * 100}%"
			min="0.1"
			max="3.0"
			step="0.1"
			value={appearance.glassySpeed}
			oninput={(e) => setAppearance({ glassySpeed: parseFloat(e.currentTarget.value) })}
			aria-label="Glassy animation speed"
		/>
		<span class="w-10 text-right text-xs font-mono text-muted-foreground">{appearance.glassySpeed.toFixed(1)}x</span>
	</div>
{/snippet}

{#snippet glassyLightnessSlider()}
	<div class="flex items-center gap-3 w-48">
		<input
			type="range"
			class="range flex-1"
			style="--pct:{((appearance.glassyLightness - 0.1) / 0.9) * 100}%"
			min="0.1"
			max="1.0"
			step="0.05"
			value={appearance.glassyLightness}
			oninput={(e) => setAppearance({ glassyLightness: parseFloat(e.currentTarget.value) })}
			aria-label="Glassy brightness and opacity"
		/>
		<span class="w-10 text-right text-xs font-mono text-muted-foreground">{Math.round(appearance.glassyLightness * 100)}%</span>
	</div>
{/snippet}

{#snippet glassyBlurSlider()}
	<div class="flex items-center gap-3 w-48">
		<input
			type="range"
			class="range flex-1"
			style="--pct:{(appearance.glassyBlur / 100) * 100}%"
			min="0"
			max="100"
			step="2"
			value={appearance.glassyBlur}
			oninput={(e) => setAppearance({ glassyBlur: parseInt(e.currentTarget.value, 10) })}
			aria-label="Glassy blur radius"
		/>
		<span class="w-10 text-right text-xs font-mono text-muted-foreground">{appearance.glassyBlur}px</span>
	</div>
{/snippet}

{#snippet glassySaturationSlider()}
	<div class="flex items-center gap-3 w-48">
		<input
			type="range"
			class="range flex-1"
			style="--pct:{(appearance.glassySaturation / 2.0) * 100}%"
			min="0.0"
			max="2.0"
			step="0.05"
			value={appearance.glassySaturation}
			oninput={(e) => setAppearance({ glassySaturation: parseFloat(e.currentTarget.value) })}
			aria-label="Glassy saturation"
		/>
		<span class="w-10 text-right text-xs font-mono text-muted-foreground">{Math.round(appearance.glassySaturation * 100)}%</span>
	</div>
{/snippet}

{#snippet fullscreenWarpSlider()}
	<div class="flex items-center gap-3 w-48">
		<input
			type="range"
			class="range flex-1"
			style="--pct:{((appearance.fullscreenWarp) / 3.0) * 100}%"
			min="0"
			max="3.0"
			step="0.1"
			value={appearance.fullscreenWarp}
			oninput={(e) => setAppearance({ fullscreenWarp: parseFloat(e.currentTarget.value) })}
			aria-label="Fullscreen warping intensity"
		/>
		<span class="w-10 text-right text-xs font-mono text-muted-foreground">{appearance.fullscreenWarp.toFixed(1)}x</span>
	</div>
{/snippet}

{#snippet fullscreenSpeedSlider()}
	<div class="flex items-center gap-3 w-48">
		<input
			type="range"
			class="range flex-1"
			style="--pct:{((appearance.fullscreenSpeed - 0.1) / 2.9) * 100}%"
			min="0.1"
			max="3.0"
			step="0.1"
			value={appearance.fullscreenSpeed}
			oninput={(e) => setAppearance({ fullscreenSpeed: parseFloat(e.currentTarget.value) })}
			aria-label="Fullscreen animation speed"
		/>
		<span class="w-10 text-right text-xs font-mono text-muted-foreground">{appearance.fullscreenSpeed.toFixed(1)}x</span>
	</div>
{/snippet}

{#snippet fullscreenLightnessSlider()}
	<div class="flex items-center gap-3 w-48">
		<input
			type="range"
			class="range flex-1"
			style="--pct:{((appearance.fullscreenLightness - 0.1) / 0.9) * 100}%"
			min="0.1"
			max="1.0"
			step="0.05"
			value={appearance.fullscreenLightness}
			oninput={(e) => setAppearance({ fullscreenLightness: parseFloat(e.currentTarget.value) })}
			aria-label="Fullscreen brightness and opacity"
		/>
		<span class="w-10 text-right text-xs font-mono text-muted-foreground">{Math.round(appearance.fullscreenLightness * 100)}%</span>
	</div>
{/snippet}

{#snippet fullscreenBlurSlider()}
	<div class="flex items-center gap-3 w-48">
		<input
			type="range"
			class="range flex-1"
			style="--pct:{(appearance.fullscreenBlur / 100) * 100}%"
			min="0"
			max="100"
			step="2"
			value={appearance.fullscreenBlur}
			oninput={(e) => setAppearance({ fullscreenBlur: parseInt(e.currentTarget.value, 10) })}
			aria-label="Fullscreen blur radius"
		/>
		<span class="w-10 text-right text-xs font-mono text-muted-foreground">{appearance.fullscreenBlur}px</span>
	</div>
{/snippet}

{#snippet fullscreenSaturationSlider()}
	<div class="flex items-center gap-3 w-48">
		<input
			type="range"
			class="range flex-1"
			style="--pct:{(appearance.fullscreenSaturation / 2.0) * 100}%"
			min="0.0"
			max="2.0"
			step="0.05"
			value={appearance.fullscreenSaturation}
			oninput={(e) => setAppearance({ fullscreenSaturation: parseFloat(e.currentTarget.value) })}
			aria-label="Fullscreen saturation"
		/>
		<span class="w-10 text-right text-xs font-mono text-muted-foreground">{Math.round(appearance.fullscreenSaturation * 100)}%</span>
	</div>
{/snippet}

{#snippet resetGlassyButton()}
	<Button variant="outline" size="sm" onclick={resetGlassyVisuals}>Reset Glassy visuals</Button>
{/snippet}

{#snippet resetFullscreenButton()}
	<Button variant="outline" size="sm" onclick={resetFullscreenVisuals}>Reset Fullscreen visuals</Button>
{/snippet}

{#snippet dialogOpacitySlider()}
	<div class="flex items-center gap-3 w-48">
		<input
			type="range"
			class="range flex-1"
			style="--pct:{((appearance.dialogOpacity - 0.3) / 0.7) * 100}%"
			min="0.30"
			max="1.0"
			step="0.05"
			value={appearance.dialogOpacity}
			oninput={(e) => setAppearance({ dialogOpacity: parseFloat(e.currentTarget.value) })}
			aria-label="Dialog content opacity"
		/>
		<span class="w-10 text-right text-xs font-mono text-muted-foreground">{Math.round(appearance.dialogOpacity * 100)}%</span>
	</div>
{/snippet}

{#snippet sidebarOpacitySlider()}
	<div class="flex items-center gap-3 w-48">
		<input
			type="range"
			class="range flex-1"
			style="--pct:{((appearance.sidebarOpacity - 0.1) / 0.9) * 100}%"
			min="0.10"
			max="1.0"
			step="0.05"
			value={appearance.sidebarOpacity}
			oninput={(e) => setAppearance({ sidebarOpacity: parseFloat(e.currentTarget.value) })}
			aria-label="Sidebar rail opacity"
		/>
		<span class="w-10 text-right text-xs font-mono text-muted-foreground">{Math.round(appearance.sidebarOpacity * 100)}%</span>
	</div>
{/snippet}

{#snippet cardOpacitySlider()}
	<div class="flex items-center gap-3 w-48">
		<input
			type="range"
			class="range flex-1"
			style="--pct:{((appearance.cardOpacity - 0.2) / 0.8) * 100}%"
			min="0.20"
			max="1.0"
			step="0.05"
			value={appearance.cardOpacity}
			oninput={(e) => setAppearance({ cardOpacity: parseFloat(e.currentTarget.value) })}
			aria-label="Card surface opacity"
		/>
		<span class="w-10 text-right text-xs font-mono text-muted-foreground">{Math.round(appearance.cardOpacity * 100)}%</span>
	</div>
{/snippet}

{#snippet overlayDimmingSlider()}
	<div class="flex items-center gap-3 w-48">
		<input
			type="range"
			class="range flex-1"
			style="--pct:{(appearance.overlayDimming / 0.8) * 100}%"
			min="0.0"
			max="0.80"
			step="0.05"
			value={appearance.overlayDimming}
			oninput={(e) => setAppearance({ overlayDimming: parseFloat(e.currentTarget.value) })}
			aria-label="Dialog backdrop dimming"
		/>
		<span class="w-10 text-right text-xs font-mono text-muted-foreground">{Math.round(appearance.overlayDimming * 100)}%</span>
	</div>
{/snippet}

{#snippet resetTranslucencyButton()}
	<Button variant="outline" size="sm" onclick={resetTranslucencyVisuals}>Reset translucency</Button>
{/snippet}

{#snippet accentSwatches()}
	<div class="flex flex-wrap items-center gap-2">
		<!-- The theme's own default accent swatch -->
		<button
			type="button"
			onclick={() => setCustom({ accent: null })}
			aria-pressed={!custom.accent}
			aria-label="Theme default accent"
			title="Theme default accent"
			class="theme-{theme.id} {isDark
				? 'dark'
				: ''} flex size-7 cursor-pointer items-center justify-center rounded-full bg-primary text-primary-foreground ring-offset-2 ring-offset-card transition-transform hover:scale-105 {!custom.accent
				? 'ring-2 ring-foreground/60 shadow-xs'
				: ''}"
		>
			{#if !custom.accent}
				<HugeiconsIcon icon={Tick02Icon} size={14} strokeWidth={2.6} />
			{/if}
		</button>
		<span class="mx-0.5 h-5 w-px bg-border/80"></span>
		{#each ACCENTS as hex (hex)}
			<button
				type="button"
				onclick={() => setCustom({ accent: hex })}
				aria-pressed={custom.accent?.toLowerCase() === hex.toLowerCase()}
				aria-label="Choose accent: {hex}"
				title={hex}
				class="flex size-7 cursor-pointer items-center justify-center rounded-full ring-offset-2 ring-offset-card transition-transform hover:scale-105 {custom.accent?.toLowerCase() === hex.toLowerCase() ? 'ring-2 ring-foreground/60 shadow-xs' : ''}"
				style="background:{hex}; color:{onAccent(hex)}"
			>
				{#if custom.accent?.toLowerCase() === hex.toLowerCase()}
					<HugeiconsIcon icon={Tick02Icon} size={14} strokeWidth={2.6} />
				{/if}
			</button>
		{/each}
		<!-- Custom color picker popover -->
		<Popover.Root bind:open={pickerOpen}>
			<Popover.Trigger>
				<button
					type="button"
					aria-label="Custom accent color"
					title="Custom accent color"
					class="flex size-7 cursor-pointer items-center justify-center rounded-full border border-dashed border-border ring-offset-2 ring-offset-card hover:border-foreground/50 transition-transform hover:scale-105 {customAccent ? 'ring-2 ring-foreground/60 shadow-xs' : ''}"
					style={customAccent ? `background:${customAccent}; color:${onAccent(customAccent)}` : ''}
				>
					{#if customAccent}
						<HugeiconsIcon icon={Tick02Icon} size={14} strokeWidth={2.6} />
					{:else}
						<HugeiconsIcon icon={PaintBoardIcon} size={14} strokeWidth={2} />
					{/if}
				</button>
			</Popover.Trigger>
			<Popover.Content class="w-auto p-3" align="end">
				<ColorPicker value={effective.accent} onchange={(hex) => setCustom({ accent: hex })} />
			</Popover.Content>
		</Popover.Root>
		{#if customAccent}
			<button
				type="button"
				onclick={saveCurrentAccent}
				class="cursor-pointer rounded-full border border-border/70 bg-secondary/70 px-2.5 py-1 text-[11px] font-medium text-foreground transition-colors hover:bg-secondary"
				title="Save this accent color"
			>
				+ Save
			</button>
		{/if}
		<button
			type="button"
			onclick={() => {
				const next = !appearance.lockAccent;
				if (next && !custom.accent && effective.accent) {
					setCustom({ accent: effective.accent });
				}
				setAppearance({ lockAccent: next });
			}}
			aria-pressed={appearance.lockAccent}
			class="cursor-pointer rounded-full border px-2.5 py-1 text-[11px] font-medium transition-colors {appearance.lockAccent
				? 'border-primary bg-primary text-primary-foreground'
				: 'border-border/70 bg-secondary/50 text-muted-foreground hover:bg-secondary hover:text-foreground'}"
			title="Keep this accent color automatically applied when switching theme presets"
		>
			{appearance.lockAccent ? 'Locked' : 'Lock across presets'}
		</button>
		{#if savedAccents.length > 0}
			<span class="mx-0.5 h-5 w-px bg-border/80"></span>
			{#each savedAccents as hex (hex)}
				<div class="group relative">
					<button
						type="button"
						onclick={() => setCustom({ accent: hex })}
						aria-pressed={custom.accent?.toLowerCase() === hex.toLowerCase()}
						aria-label="Saved accent: {hex}"
						title="Saved accent {hex}"
						class="flex size-7 cursor-pointer items-center justify-center rounded-full ring-offset-2 ring-offset-card transition-transform hover:scale-105 {custom.accent?.toLowerCase() === hex.toLowerCase() ? 'ring-2 ring-foreground/60 shadow-xs' : ''}"
						style="background:{hex}; color:{onAccent(hex)}"
					>
						{#if custom.accent?.toLowerCase() === hex.toLowerCase()}
							<HugeiconsIcon icon={Tick02Icon} size={14} strokeWidth={2.6} />
						{/if}
					</button>
					<button
						type="button"
						onclick={(e) => {
							e.stopPropagation();
							removeSavedAccent(hex);
						}}
						aria-label="Remove saved accent {hex}"
						title="Remove"
						class="absolute -right-1 -top-1 hidden size-3.5 cursor-pointer items-center justify-center rounded-full bg-destructive text-[9px] leading-none text-destructive-foreground shadow group-hover:flex"
					>
						×
					</button>
				</div>
			{/each}
		{/if}
	</div>
{/snippet}

{#snippet tintSlider()}
	<Slider
		type="single"
		aria-label="Background tint"
		max={360}
		step={1}
		disabled={theme.id !== 'monochrome'}
		value={effective.hue}
		onValueChange={(hue) => setCustom({ hue })}
		class="w-44 shrink-0 [&_[data-slot=slider-range]]:bg-transparent [&_[data-slot=slider-track]]:bg-[linear-gradient(to_right,#f00,#ff0,#0f0,#0ff,#00f,#f0f,#f00)]"
	/>
{/snippet}

{#snippet radiusSlider()}
	<div class="flex w-44 shrink-0 items-center gap-3">
		<input
			type="range"
			class="range flex-1 cursor-pointer"
			style="--pct:{(effective.radius / 28) * 100}%"
			aria-label="Corner radius in pixels"
			min={0}
			max={28}
			step={1}
			value={effective.radius}
			oninput={(e) => {
				const val = parseInt(e.currentTarget.value, 10);
				setCustom({ radius: Number.isNaN(val) ? 0 : val });
			}}
		/>
		<span class="w-10 shrink-0 text-right font-mono text-xs text-muted-foreground">
			{Math.round(effective.radius)}px
		</span>
	</div>
{/snippet}

{#snippet fontSelect(key: FontKey, label: string)}
	<Select.Root
		type="single"
		value={isCustomFont[key] ? 'custom' : matchFont(effective[key])}
		onValueChange={(v) => chooseFont(key, v)}
	>
		<Select.Trigger class="w-44 shrink-0" aria-label={label}>
			<span class="min-w-0 flex-1 truncate text-left" style="font-family:{effective[key]}">
				{isCustomFont[key] ? 'Custom' : familyName(effective[key])}
			</span>
		</Select.Trigger>
		<!-- max-w: a loaded font's name is whatever the file was called, and the dropdown grows to
		     its widest item. -->
		<Select.Content class="max-w-64">
			{#each FONTS as f (f.value)}
				<Select.Item value={f.value} label={f.label}>
					<span class="block truncate" style="font-family:{f.value}">{f.label}</span>
				</Select.Item>
			{/each}
			{#if custom.fontFiles.length}
				<Select.Group>
					<Select.GroupHeading>Your fonts</Select.GroupHeading>
					{#each fileFonts() as f (f.value)}
						<Select.Item value={f.value} label={f.label}>
							<span class="block truncate" style="font-family:{f.value}">{f.label}</span>
						</Select.Item>
					{/each}
				</Select.Group>
			{/if}
			<Select.Item value="custom" label="Custom">Custom…</Select.Item>
		</Select.Content>
	</Select.Root>
{/snippet}

{#snippet fontInput(key: FontKey, label: string)}
	<Input
		value={fontName[key]}
		oninput={(e) => typeFont(key, e.currentTarget.value)}
		placeholder="Font installed on this computer, e.g. Inter"
		aria-label="{label} family name"
		spellcheck={false}
		style="font-family:{effective[key]}"
	/>
	<!-- Probes the *applied* family, not the half-typed one: measuring a font on every keystroke is
	     the other half of #97, and a name mid-typing is never installed anyway. -->
	{#if fontName[key].trim() && !fontAvailable(familyName(effective[key]))}
		<p class="mt-1.5 text-xs text-muted-foreground">
			Not installed — install the font, then reopen settings.
		</p>
	{/if}
{/snippet}

{#snippet addFontButton()}
	<Button variant="outline" size="sm" class="shrink-0" onclick={pickFontFiles}>Add font…</Button>
{/snippet}

{#snippet fontFileList()}
	<div class="flex flex-col gap-1.5">
		{#each custom.fontFiles as path (path)}
			<div class="flex items-center gap-3 rounded-lg bg-secondary/60 py-1.5 pr-1.5 pl-3 text-sm">
				<!-- The name is the identity; the path only earns a tooltip. A font called
				     BigBlueTerm437NerdFontMono-Regular is wider than the modal. -->
				<span class="min-w-0 flex-1 truncate" style="font-family:'{fileFamily(path)}'" title={path}>
					{fileFamily(path)}
				</span>
				<button
					type="button"
					onclick={() => removeFontFile(path)}
					aria-label="Remove {fileFamily(path)}"
					class="flex size-6 shrink-0 cursor-pointer items-center justify-center rounded text-muted-foreground transition-colors hover:bg-accent hover:text-accent-foreground"
				>
					<HugeiconsIcon icon={Cancel01Icon} size={14} />
				</button>
			</div>
		{/each}
	</div>
{/snippet}

{#snippet resetButton()}
	<Button
		variant="outline"
		size="sm"
		disabled={isDefaultCustom()}
		onclick={() => {
			resetCustom();
			isCustomFont = { fontSans: false, fontHeading: false, fontLyrics: false };
			fontName = { fontSans: '', fontHeading: '', fontLyrics: '' };
		}}
	>
		Reset
	</Button>
{/snippet}

{#snippet qualityPicker()}
	<Select.Root
		type="single"
		value={quality}
		onValueChange={(v) => v && setQuality(v)}
	>
		<Select.Trigger class="h-8 min-w-56 text-xs bg-muted/40 cursor-pointer" aria-label="Audio quality">
			{QUALITIES.find((q) => q.id === quality)?.label ?? quality}
		</Select.Trigger>
		<Select.Content class="max-w-80">
			{#each QUALITIES as q (q.id)}
				<Select.Item value={q.id} label={q.label} class="text-xs cursor-pointer">
					{q.label}
				</Select.Item>
			{/each}
		</Select.Content>
	</Select.Root>
{/snippet}

{#snippet dolbyAtmosSwitch()}
	<Switch
		checked={settings.dolby_atmos === 'true' || settings.quality === 'DOLBY_ATMOS'}
		disabled={settings.quality === 'HI_RES_LOSSLESS'}
		onCheckedChange={(on) => setDolbyAtmosSetting(on)}
		aria-label="Dolby Atmos"
	/>
{/snippet}

{#snippet directAddonStreamingSwitch()}
	<Switch
		checked={directAddonStreamingOn}
		onCheckedChange={setDirectAddonStreaming}
		aria-label="Direct addon streaming"
	/>
{/snippet}

{#snippet downloadQualityPicker()}
	<Select.Root
		type="single"
		value={downloadQuality}
		onValueChange={(v) => v && setDownloadQuality(v)}
	>
		<Select.Trigger class="h-8 min-w-56 text-xs bg-muted/40 cursor-pointer" aria-label="Download audio quality">
			{DOWNLOAD_QUALITIES.find((q) => q.id === downloadQuality)?.label ?? downloadQuality}
		</Select.Trigger>
		<Select.Content class="max-w-80">
			{#each DOWNLOAD_QUALITIES as q (q.id)}
				<Select.Item value={q.id} label={q.label} class="text-xs cursor-pointer">
					{q.label}
				</Select.Item>
			{/each}
		</Select.Content>
	</Select.Root>
{/snippet}

{#snippet downloadAskSwitch()}<Switch checked={downloadAskOn} onCheckedChange={setDownloadAlwaysAsk} />{/snippet}

{#snippet openAddonsTabButton()}
	<Button
		variant="outline"
		size="sm"
		class="h-8 text-xs cursor-pointer gap-1"
		onclick={() => (tab = 'addons')}
	>
		Configure Addons →
	</Button>
{/snippet}

{#snippet communityAddonsMasterSwitch()}
	<Switch
		checked={communityAddonsEnabled}
		onCheckedChange={toggleCommunityAddonsEnabled}
	/>
{/snippet}

{#snippet clientList()}
	<p class="mb-3 max-w-prose text-xs leading-relaxed text-muted-foreground">
		Clients provide playback streams. You can benchmark connection latencies or specify custom fallback priority.
	</p>
	<div class="mb-3 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border/60 bg-muted/40 dark:bg-muted/20 backdrop-blur-sm p-2.5">
		<div class="flex items-center gap-2">
			<Button
				variant="outline"
				size="sm"
				class="h-8 gap-1.5 text-xs font-medium cursor-pointer"
				onclick={runClientBenchmark}
				disabled={benchmarkingClients}
			>
				<HugeiconsIcon icon={FlashIcon} class="h-3.5 w-3.5 text-amber-500 {benchmarkingClients ? 'animate-spin' : ''}" />
				{benchmarkingClients ? 'Testing latencies…' : 'Test Latencies'}
			</Button>
		</div>
		<div class="flex items-center gap-2">
			<span class="text-xs text-muted-foreground">Auto-rank by latency</span>
			<Switch checked={autoRankClients} onCheckedChange={toggleAutoRank} />
		</div>
	</div>
	<div class="flex flex-col gap-2">
		{#each clients as name, i (name)}
			{@const stat = clientStats[name]}
			<div class="flex items-center justify-between rounded-lg bg-muted/50 dark:bg-muted/30 py-1.5 pr-2 pl-3">
				<div class="flex items-center gap-2">
					{#if !autoRankClients}
						<div class="flex flex-col gap-0.5">
							<button
								type="button"
								class="flex h-3.5 w-3.5 cursor-pointer items-center justify-center rounded text-muted-foreground hover:bg-accent hover:text-foreground disabled:opacity-30"
								disabled={i === 0}
								onclick={() => moveClientUp(i)}
								title="Move up priority"
							>
								<HugeiconsIcon icon={ArrowUp01Icon} class="h-3 w-3" />
							</button>
							<button
								type="button"
								class="flex h-3.5 w-3.5 cursor-pointer items-center justify-center rounded text-muted-foreground hover:bg-accent hover:text-foreground disabled:opacity-30"
								disabled={i === clients.length - 1}
								onclick={() => moveClientDown(i)}
								title="Move down priority"
							>
								<HugeiconsIcon icon={ArrowDown01Icon} class="h-3 w-3" />
							</button>
						</div>
						<span class="w-4 text-center font-mono text-[11px] text-muted-foreground">#{i + 1}</span>
					{/if}
					<span class="font-mono text-xs">{name}</span>
					{#if stat}
						<span
							class="rounded px-1.5 py-0.5 text-[10px] font-medium {stat.penalty > 0
								? 'bg-amber-500/15 text-amber-400'
								: stat.latency_ms < 250
									? 'bg-emerald-500/15 text-emerald-400'
									: 'bg-muted text-muted-foreground'}"
						>
							{stat.penalty > 0 ? '⚠️ Demoted' : `⚡ ${Math.round(stat.latency_ms)}ms`}
						</span>
					{/if}
				</div>
				<Switch checked={!disabled.has(name)} onCheckedChange={() => toggleClient(name)} />
			</div>
		{/each}
	</div>
{/snippet}

{#snippet proxyForm()}
	<form
		class="flex gap-2"
		onsubmit={(e) => {
			e.preventDefault();
			saveProxy();
		}}
	>
		<Input bind:value={proxyInput} placeholder="http://host:port (blank = none)" />
		<Button type="submit" variant="outline">Save</Button>
	</form>
{/snippet}

{#snippet cacheStatsBreakdown()}
	{#if cacheStats}
		<div class="grid grid-cols-3 gap-2 pt-1 pb-1">
			<div class="rounded-lg border border-border/60 bg-muted/30 p-2.5 text-center">
				<span class="text-[10px] uppercase font-semibold text-muted-foreground block">Audio Buffers</span>
				<span class="text-xs font-mono font-medium text-foreground mt-0.5 block">{formatBytes(cacheStats.audio_cache_bytes)}</span>
				<button
					type="button"
					onclick={() => clearCacheKind('audio')}
					disabled={clearing || cacheStats.audio_cache_bytes === 0}
					class="mt-1.5 text-[10px] text-destructive hover:underline cursor-pointer disabled:opacity-40"
				>
					Clear audio
				</button>
			</div>
			<div class="rounded-lg border border-border/60 bg-muted/30 p-2.5 text-center">
				<span class="text-[10px] uppercase font-semibold text-muted-foreground block">Cipher Cache</span>
				<span class="text-xs font-mono font-medium text-foreground mt-0.5 block">{formatBytes(cacheStats.cipher_cache_bytes)}</span>
				<button
					type="button"
					onclick={() => clearCacheKind('cipher')}
					disabled={clearing || cacheStats.cipher_cache_bytes === 0}
					class="mt-1.5 text-[10px] text-destructive hover:underline cursor-pointer disabled:opacity-40"
				>
					Clear cipher
				</button>
			</div>
			<div class="rounded-lg border border-border/60 bg-muted/30 p-2.5 text-center">
				<span class="text-[10px] uppercase font-semibold text-muted-foreground block">Local Covers</span>
				<span class="text-xs font-mono font-medium text-foreground mt-0.5 block">{formatBytes(cacheStats.covers_cache_bytes)}</span>
				<button
					type="button"
					onclick={() => clearCacheKind('covers')}
					disabled={clearing || cacheStats.covers_cache_bytes === 0}
					class="mt-1.5 text-[10px] text-destructive hover:underline cursor-pointer disabled:opacity-40"
				>
					Clear covers
				</button>
			</div>
		</div>
	{/if}
{/snippet}

{#snippet cacheLimitSelector()}
	<select
		value={cacheLimitMb ?? 0}
		onchange={(e) => {
			const val = parseInt(e.currentTarget.value, 10);
			updateCacheLimit(val === 0 ? null : val);
		}}
		class="h-8 rounded-md border border-border bg-background px-2.5 text-xs text-foreground focus:outline-none focus:ring-1 focus:ring-primary"
	>
		<option value={0}>Unlimited</option>
		<option value={512}>512 MB</option>
		<option value={1024}>1 GB</option>
		<option value={2048}>2 GB</option>
		<option value={4096}>4 GB</option>
		<option value={8192}>8 GB</option>
	</select>
{/snippet}

{#snippet clearButton()}
	<Button variant="destructive" size="sm" onclick={() => clearCacheKind('all')} disabled={clearing}>
		{clearing ? 'Clearing…' : 'Clear all caches'}
	</Button>
{/snippet}

{#snippet updateButton()}
	{#if updateState.available && !updateState.canInstall}
		<Button size="sm" onclick={openDownloadPage}>Download</Button>
	{:else if updateState.available}
		<Button size="sm" onclick={installUpdate} disabled={updateState.installing}>
			{updateState.installing ? 'Updating…' : 'Update now'}
		</Button>
	{:else}
		<Button variant="outline" size="sm" onclick={checkUpdates} disabled={updateState.checking}>
			{updateState.checking ? 'Checking…' : 'Check for updates'}
		</Button>
	{/if}
{/snippet}

{#snippet updateAlert()}
	<Alert variant={updateResult?.error ? 'destructive' : 'default'}>
		<AlertDescription>{updateResult?.message}</AlertDescription>
	</Alert>
{/snippet}

{#snippet changelog()}
	<Changelog current={version} />
{/snippet}

{#snippet appLogsControls()}
	<div class="flex items-center gap-2">
		<Button variant="outline" size="sm" onclick={toggleAppLogs} disabled={appLogsLoading}>
			{appLogsOpen ? 'Hide logs' : 'View logs'}
		</Button>
		<Button variant="secondary" size="sm" onclick={copyAppLogs} disabled={appLogsLoading}>
			{appLogsCopied ? 'Copied!' : 'Copy logs'}
		</Button>
	</div>
{/snippet}

{#snippet appLogsViewer()}
	<div class="mt-2 space-y-2">
		<div class="flex items-center justify-between text-[11px] text-muted-foreground">
			<span class="truncate">{appLogsPath}</span>
			<button
				type="button"
				class="shrink-0 font-medium text-primary hover:underline"
				onclick={loadAppLogs}
				disabled={appLogsLoading}
			>
				{appLogsLoading ? 'Refreshing…' : 'Refresh'}
			</button>
		</div>
		<pre
			class="max-h-64 overflow-auto rounded-lg border border-border/60 bg-background/80 p-3 font-mono text-[11px] leading-relaxed text-foreground/90 whitespace-pre-wrap break-all select-text"
		>{appLogsText}</pre>
	</div>
{/snippet}

<LyricsDraftsDialog bind:open={draftsOpen} onchange={() => (draftCount = listDrafts(Object.entries(localStorage)).length)} />
