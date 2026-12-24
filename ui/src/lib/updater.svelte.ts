// Auto-update via Tauri's updater plugin with live progress and direct GitHub installer fallback.
import { check, type Update } from '@tauri-apps/plugin-updater';
import { relaunch } from '@tauri-apps/plugin-process';
import { getVersion } from '@tauri-apps/api/app';
import { toast } from './player.svelte';
import {
	canSelfUpdate,
	downloadAndRunInstaller,
	getSettings,
	onUpdateDownloadProgress,
	openExternal
} from './api';
import { friendlyNetError } from './neterr';

const RELEASES_URL = 'https://github.com/Neo-XD/nocturne-music/releases/latest';
const RELEASES_API = 'https://api.github.com/repos/Neo-XD/nocturne-music/releases/latest';

export const QUIET_INTERVAL_MS = 6 * 60 * 60 * 1000;

export interface UpdateInfo {
	version: string;
	currentVersion: string;
	notes: string;
	publishedAt: string | null;
	releaseUrl: string;
	installerUrl: string | null;
	installerName: string | null;
}

export const updateState = $state({
	available: null as UpdateInfo | null,
	canInstall: true,
	checking: false,
	installing: false,
	dialogOpen: false,
	stage: 'idle' as 'idle' | 'downloading' | 'installing' | 'error',
	progress: 0,
	downloadedBytes: 0,
	totalBytes: 0,
	error: null as string | null
});

let pending: Update | null = null;
let popupShownThisLaunch = false;

function isNewer(latest: string, current: string): boolean {
	const split = (v: string) => {
		const clean = v.replace(/^v/, '');
		const [core, pre] = clean.split('-', 2);
		const nums = core.split('.').map((p) => parseInt(p, 10) || 0);
		return { nums, pre: pre ?? '' };
	};
	const l = split(latest);
	const c = split(current);
	for (let i = 0; i < 3; i++) {
		const ln = l.nums[i] ?? 0;
		const cn = c.nums[i] ?? 0;
		if (ln !== cn) return ln > cn;
	}
	if (!l.pre && c.pre) return true;
	if (l.pre && !c.pre) return false;
	return l.pre.localeCompare(c.pre, undefined, { numeric: true }) > 0;
}

interface ReleaseAsset {
	name: string;
	browser_download_url: string;
}

function pickInstallerAsset(assets: ReleaseAsset[]): ReleaseAsset | null {
	const ua = typeof navigator !== 'undefined' ? navigator.userAgent.toLowerCase() : '';
	const platform = typeof navigator !== 'undefined' ? (navigator.platform || '').toLowerCase() : '';
	const archHint = `${ua} ${platform}`;
	const isArm = archHint.includes('arm64') || archHint.includes('aarch64');
	const isX64 = /\b(x86_64|x64|amd64|win64|wow64)\b/.test(archHint);
	const archRe = isArm ? /(?:aarch64|arm64)/i : isX64 ? /(?:x64|x86_64|amd64)/i : null;

	const pick = (osFilter: (name: string) => boolean) => {
		const matching = assets.filter((a) => osFilter(a.name));
		if (archRe) {
			const archMatch = matching.find((a) => archRe.test(a.name));
			if (archMatch) return archMatch;
		}
		return matching[0] ?? null;
	};

	const isWin = ua.includes('windows') || ua.includes('win64') || ua.includes('win32');
	const isMac = ua.includes('mac os') || ua.includes('macintosh');
	if (isWin) {
		return (
			pick((n) => /setup\.exe$/i.test(n)) ??
			pick((n) => /\.exe$/i.test(n)) ??
			pick((n) => /\.msi$/i.test(n)) ??
			null
		);
	}
	if (isMac) {
		return pick((n) => /\.dmg$/i.test(n));
	}
	return pick((n) => /\.AppImage$/i.test(n));
}

async function fetchLatestReleaseMeta(): Promise<{
	tag: string;
	notes: string;
	publishedAt: string | null;
	releaseUrl: string;
	installer: ReleaseAsset | null;
} | null> {
	try {
		const res = await fetch(RELEASES_API, {
			headers: { Accept: 'application/vnd.github.v3+json' }
		});
		if (!res.ok) return null;
		const data = await res.json();
		const tag = String(data.tag_name || '').replace(/^v/, '');
		const assets: ReleaseAsset[] = Array.isArray(data.assets) ? data.assets : [];
		return {
			tag,
			notes: String(data.body || '').trim(),
			publishedAt: data.published_at ? String(data.published_at) : null,
			releaseUrl: data.html_url ? String(data.html_url) : RELEASES_URL,
			installer: pickInstallerAsset(assets)
		};
	} catch {
		return null;
	}
}

async function look(openDialogOnFind = false): Promise<boolean> {
	const currentVersion = await getVersion().catch(() => '');
	const releaseMeta = await fetchLatestReleaseMeta();

	try {
		const u = await check();
		if (u) {
			pending = u;
			const selfUp = await canSelfUpdate().catch(() => false);
			updateState.canInstall = selfUp || Boolean(releaseMeta?.installer);
			updateState.available = {
				version: u.version,
				currentVersion,
				notes: (u.body || releaseMeta?.notes || '').trim(),
				publishedAt: u.date ?? releaseMeta?.publishedAt ?? null,
				releaseUrl: releaseMeta?.releaseUrl ?? RELEASES_URL,
				installerUrl: releaseMeta?.installer?.browser_download_url ?? null,
				installerName: releaseMeta?.installer?.name ?? null
			};
			if (openDialogOnFind && !popupShownThisLaunch) {
				popupShownThisLaunch = true;
				updateState.dialogOpen = true;
			}
			return true;
		}
	} catch (e) {
		console.debug('Tauri update check:', e);
	}

	if (releaseMeta?.tag && currentVersion && isNewer(releaseMeta.tag, currentVersion)) {
		pending = null;
		updateState.canInstall = Boolean(releaseMeta.installer);
		updateState.available = {
			version: releaseMeta.tag,
			currentVersion,
			notes: releaseMeta.notes,
			publishedAt: releaseMeta.publishedAt,
			releaseUrl: releaseMeta.releaseUrl,
			installerUrl: releaseMeta.installer?.browser_download_url ?? null,
			installerName: releaseMeta.installer?.name ?? null
		};
		if (openDialogOnFind && !popupShownThisLaunch) {
			popupShownThisLaunch = true;
			updateState.dialogOpen = true;
		}
		return true;
	}

	pending = null;
	return false;
}

export async function checkForUpdatesQuiet() {
	try {
		if (updateState.available) return;
		if ((await getSettings()).update_banner === 'false') return;
		await look(true);
	} catch (e) {
		console.debug('update check failed', e);
	}
}

export async function checkForUpdatesInteractive(): Promise<{ message: string; error: boolean }> {
	updateState.checking = true;
	try {
		if (await look(false)) {
			updateState.dialogOpen = true;
			return { message: `Update available: v${updateState.available!.version}`, error: false };
		}
		return { message: 'You are running the latest version', error: false };
	} catch (e) {
		const detail = friendlyNetError(String(e), 'No internet connection or server unreachable');
		return { message: `Update check failed: ${detail}`, error: true };
	} finally {
		updateState.checking = false;
	}
}

export function openDownloadPage() {
	const url = updateState.available?.releaseUrl || RELEASES_URL;
	openExternal(url).catch((e) => toast.error(`Couldn't open the browser: ${e}`));
}

export async function installUpdate() {
	if (!updateState.available || updateState.installing) return;
	updateState.installing = true;
	updateState.stage = 'downloading';
	updateState.progress = 0;
	updateState.downloadedBytes = 0;
	updateState.totalBytes = 0;
	updateState.error = null;

	// 1. Try native Tauri signed updater first when available.
	if (pending && (await canSelfUpdate().catch(() => false))) {
		try {
			let downloaded = 0;
			let total = 0;
			await pending.downloadAndInstall((event) => {
				if (event.event === 'Started') {
					total = event.data.contentLength ?? 0;
					updateState.totalBytes = total;
				} else if (event.event === 'Progress') {
					downloaded += event.data.chunkLength;
					updateState.downloadedBytes = downloaded;
					if (total > 0) {
						updateState.progress = Math.min(100, (downloaded / total) * 100);
					}
				} else if (event.event === 'Finished') {
					updateState.progress = 100;
					updateState.stage = 'installing';
				}
			});
			await relaunch();
			return;
		} catch (e) {
			const raw = String(e);
			// Never downgrade to the fallback installer when signature/integrity verification fails.
			if (/signature|verify|invalid\s+sig|minisign|integrity/i.test(raw)) {
				const msg = `Update verification failed: ${raw}`;
				updateState.stage = 'error';
				updateState.error = msg;
				toast.error(msg);
				updateState.installing = false;
				return;
			}
			console.warn('Tauri native updater failed, trying direct installer fallback:', e);
		}
	}

	// 2. Fallback: stream the GitHub Release installer directly and launch it.
	const info = updateState.available;
	if (info?.installerUrl && info.installerName) {
		let unlisten: (() => void) | null = null;
		try {
			unlisten = await onUpdateDownloadProgress((p) => {
				updateState.downloadedBytes = p.downloaded_bytes;
				updateState.totalBytes = p.total_bytes ?? 0;
				updateState.progress = p.percent;
				if (p.percent >= 100) {
					updateState.stage = 'installing';
				}
			});
			await downloadAndRunInstaller(info.installerUrl, info.installerName);
			toast.success('Installer launched — follow the prompts to finish updating.');
			updateState.installing = false;
			updateState.stage = 'idle';
			updateState.dialogOpen = false;
			return;
		} catch (e) {
			const msg = friendlyNetError(String(e), String(e));
			updateState.stage = 'error';
			updateState.error = msg;
			toast.error(`Update download failed: ${msg}`);
			updateState.installing = false;
			return;
		} finally {
			unlisten?.();
		}
	}

	// 3. Final fallback: open the GitHub release page.
	openDownloadPage();
	updateState.installing = false;
	updateState.stage = 'idle';
}
