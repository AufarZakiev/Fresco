import { useEventBus } from "@vueuse/core";

const INSTALL_ONBOARDING_EVENT_KEY = "boinc-install-onboarding";

/**
 * - `requested`: ConnectView asks App.vue, the owner of the install dialog,
 *   to offer the BOINC install again (e.g. after an earlier Skip).
 * - `finished`: the dialog closed without connecting, so the client's paths
 *   may have changed under an already mounted ConnectView.
 */
export type InstallOnboardingEvent = "requested" | "finished";

export function useInstallOnboardingBus() {
  return useEventBus<InstallOnboardingEvent>(INSTALL_ONBOARDING_EVENT_KEY);
}
