import * as api from './api';
import { toast } from './player.svelte';

export const limusicState = $state({
	signedIn: false,
	anonymous: false,
	handle: null as string | null,
	account: null as api.LimusicAccount | null,
	providers: [] as string[],
	pendingCode: null as string | null,
	loading: false
});

export async function refreshLimusicAccount() {
	limusicState.loading = true;
	try {
		const [status, prov] = await Promise.all([
			api.limusicStatus().catch(() => ({ signed_in: false, handle: null, anonymous: false })),
			api.limusicProviders().catch(() => ({ anonymous: true, providers: [] }))
		]);
		limusicState.signedIn = status.signed_in;
		limusicState.handle = status.handle ?? null;
		limusicState.anonymous = status.anonymous;
		limusicState.providers = prov.providers;
		if (status.signed_in) {
			const me = await api.limusicMe().catch(() => null);
			limusicState.account = me;
			if (me) {
				limusicState.handle = me.handle ?? null;
				limusicState.anonymous = me.anonymous;
			}
		} else {
			limusicState.account = null;
		}
	} finally {
		limusicState.loading = false;
	}
}

export async function startLimusicSignIn(provider: string) {
	try {
		const code = await api.limusicSignIn(provider);
		limusicState.pendingCode = code;
	} catch (e) {
		toast.error(`Sign-in failed: ${e}`);
	}
}

export async function cancelLimusicSignIn() {
	await api.limusicCancel().catch(() => {});
	limusicState.pendingCode = null;
}

export async function signOutLimusic() {
	await api.limusicSignOut().catch(() => {});
	limusicState.signedIn = false;
	limusicState.handle = null;
	limusicState.anonymous = false;
	limusicState.account = null;
	limusicState.pendingCode = null;
}
