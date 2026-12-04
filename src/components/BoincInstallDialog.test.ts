import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { mount, type VueWrapper } from "@vue/test-utils";
import BoincInstallDialog from "./BoincInstallDialog.vue";
import type { BoincInstallOptions } from "../types/boinc";

vi.mock("@vueuse/integrations/useFocusTrap", () => ({
  useFocusTrap: () => ({
    activate: vi.fn(),
    deactivate: vi.fn(),
  }),
}));

const DOWNLOAD_URL = "https://boinc.berkeley.edu/download.php";

function macosOptions(): BoincInstallOptions {
  return {
    boinc_present: false,
    platform: "macos",
    package_managers: [],
    official_download_url: DOWNLOAD_URL,
  };
}

function linuxAptOptions(): BoincInstallOptions {
  return {
    boinc_present: false,
    platform: "linux",
    package_managers: ["apt"],
    official_download_url: DOWNLOAD_URL,
  };
}

function linuxWithoutPackageManagerOptions(): BoincInstallOptions {
  return {
    boinc_present: false,
    platform: "linux",
    package_managers: [],
    official_download_url: DOWNLOAD_URL,
  };
}

function windowsOptions(): BoincInstallOptions {
  return {
    boinc_present: false,
    platform: "windows",
    package_managers: [],
    official_download_url: DOWNLOAD_URL,
  };
}

function clearBody() {
  document.body.replaceChildren();
}

let mountedWrappers: VueWrapper<unknown>[] = [];

function mountDialog(options: BoincInstallOptions, installing = false) {
  const wrapper = mount(BoincInstallDialog, {
    props: { open: true, options, installing },
    global: {
      mocks: {
        $t: (key: string) => key,
      },
    },
  });
  mountedWrappers.push(wrapper);
  return wrapper;
}

describe("BoincInstallDialog", () => {
  beforeEach(() => {
    clearBody();
  });

  afterEach(() => {
    // Tear down every wrapper mounted in the test so the global Escape
    // keystroke listener registered by `onKeyStroke` is removed; otherwise
    // listeners accumulate across tests and one Escape fires many handlers.
    mountedWrappers.forEach((w) => w.unmount());
    mountedWrappers = [];
  });

  it("does not render when closed", () => {
    const wrapper = mount(BoincInstallDialog, {
      props: { open: false, options: macosOptions(), installing: false },
      global: { mocks: { $t: (k: string) => k } },
    });
    mountedWrappers.push(wrapper);
    expect(document.body.querySelector(".dialog-overlay")).toBeNull();
  });

  it("macOS: emits install when the install button is clicked", async () => {
    const wrapper = mountDialog(macosOptions());
    const btn = document.body.querySelector(
      '[data-testid="install-btn"]',
    ) as HTMLElement;
    expect(btn).not.toBeNull();
    btn.click();
    await wrapper.vm.$nextTick();
    expect(wrapper.emitted("install")).toBeTruthy();
  });

  it("macOS: install button is disabled while installing", () => {
    mountDialog(macosOptions(), true);
    const btn = document.body.querySelector(
      '[data-testid="install-btn"]',
    ) as HTMLButtonElement;
    expect(btn.disabled).toBe(true);
    expect(
      document.body.querySelector('[data-testid="install-progress"]')
        ?.textContent,
    ).toContain("onboarding.install.installInProgress");
  });

  it("macOS: explains the per-user install and offers the official installer", async () => {
    const wrapper = mountDialog(macosOptions());
    const lead = document.body.querySelector('[data-testid="macos-lead"]');
    expect(lead?.textContent).toContain("onboarding.install.macosLead");

    const link = document.body.querySelector(
      '[data-testid="official-installer-link"]',
    ) as HTMLElement;
    link.click();
    await wrapper.vm.$nextTick();

    expect(wrapper.emitted("openOfficialInstaller")?.[0]).toEqual([
      DOWNLOAD_URL,
    ]);
    // `openUrl` closes the onboarding; looking at the installer must not.
    expect(wrapper.emitted("openUrl")).toBeUndefined();
  });

  it("macOS: disables the official installer link while installing", () => {
    mountDialog(macosOptions(), true);
    const link = document.body.querySelector(
      '[data-testid="official-installer-link"]',
    ) as HTMLButtonElement;
    expect(link.disabled).toBe(true);
  });

  it("macOS: keeps Skip ahead of the official installer link in focus order", () => {
    mountDialog(macosOptions());
    const focusable = [...document.body.querySelectorAll("button")].map(
      (button) => button.dataset.testid,
    );
    expect(focusable).toEqual([
      "skip-btn",
      "install-btn",
      "official-installer-link",
    ]);
  });

  it("Linux+apt: emits copyCommand with the apt command", async () => {
    const wrapper = mountDialog(linuxAptOptions());
    const pre = document.body.querySelector(
      '[data-testid="linux-primary-command"]',
    ) as HTMLElement;
    expect(pre.textContent).toContain("sudo apt install boinc-client");
    const copyBtn = document.body.querySelector(
      '[data-testid="linux-copy-btn"]',
    ) as HTMLElement;
    copyBtn.click();
    await wrapper.vm.$nextTick();
    const emitted = wrapper.emitted("copyCommand");
    expect(emitted).toBeTruthy();
    expect(emitted?.[0]).toEqual(["sudo apt install boinc-client"]);
  });

  it("Linux without a package manager: emits openUrl with the download URL", async () => {
    const wrapper = mountDialog(linuxWithoutPackageManagerOptions());
    const btn = document.body.querySelector(
      '[data-testid="download-btn"]',
    ) as HTMLElement;
    btn.click();
    await wrapper.vm.$nextTick();
    expect(wrapper.emitted("openUrl")?.[0]).toEqual([DOWNLOAD_URL]);
    expect(
      document.body.querySelector('[data-testid="install-btn"]'),
    ).toBeNull();
  });

  it("Windows: installs BOINC itself instead of sending the user to the website", async () => {
    const wrapper = mountDialog(windowsOptions());
    const lead = document.body.querySelector('[data-testid="windows-lead"]');
    expect(lead?.textContent).toContain("onboarding.install.windowsLead");
    expect(
      document.body.querySelector('[data-testid="download-btn"]'),
    ).toBeNull();

    const btn = document.body.querySelector(
      '[data-testid="install-btn"]',
    ) as HTMLElement;
    expect(btn.textContent).toContain("onboarding.install.installAction");
    btn.click();
    await wrapper.vm.$nextTick();
    expect(wrapper.emitted("install")).toBeTruthy();
  });

  it("Windows: tells the user to expect the administrator prompt while installing", () => {
    mountDialog(windowsOptions(), true);
    const btn = document.body.querySelector(
      '[data-testid="install-btn"]',
    ) as HTMLButtonElement;
    expect(btn.disabled).toBe(true);
    expect(
      document.body.querySelector('[data-testid="install-progress"]')
        ?.textContent,
    ).toContain("onboarding.install.windowsInProgress");
  });

  it("Windows: offers the official installer without closing the onboarding", async () => {
    const wrapper = mountDialog(windowsOptions());
    const link = document.body.querySelector(
      '[data-testid="official-installer-link"]',
    ) as HTMLElement;
    expect(link.textContent).toContain(
      "onboarding.install.windowsOfficialInstaller",
    );
    link.click();
    await wrapper.vm.$nextTick();

    expect(wrapper.emitted("openOfficialInstaller")?.[0]).toEqual([
      DOWNLOAD_URL,
    ]);
    expect(wrapper.emitted("openUrl")).toBeUndefined();
  });

  it("emits skip on Escape", async () => {
    const wrapper = mount(BoincInstallDialog, {
      props: { open: false, options: macosOptions(), installing: false },
      global: { mocks: { $t: (k: string) => k } },
    });
    mountedWrappers.push(wrapper);
    await wrapper.setProps({ open: true });
    await wrapper.vm.$nextTick();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    await wrapper.vm.$nextTick();
    expect(wrapper.emitted("skip")).toBeTruthy();
  });

  it("emits skip when the Skip button is clicked", async () => {
    const wrapper = mountDialog(macosOptions());
    const btn = document.body.querySelector(
      '[data-testid="skip-btn"]',
    ) as HTMLElement;
    btn.click();
    await wrapper.vm.$nextTick();
    expect(wrapper.emitted("skip")).toBeTruthy();
  });

  it("Skip is disabled while installing (prevents racing the install)", () => {
    mountDialog(macosOptions(), true);
    const btn = document.body.querySelector(
      '[data-testid="skip-btn"]',
    ) as HTMLButtonElement;
    expect(btn.disabled).toBe(true);
  });
});
