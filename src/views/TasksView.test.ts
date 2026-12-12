import { describe, it, expect, vi, beforeEach } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { flushPromises, mount } from "@vue/test-utils";
import { setActivePinia, createPinia } from "pinia";
import TasksView from "./TasksView.vue";
import { useTasksStore } from "../stores/tasks";
import { useToastStore } from "../stores/toast";
import { useProjectsStore } from "../stores/projects";
import type { TaskResult } from "../types/boinc";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

function makeTask(overrides: Partial<TaskResult> = {}): TaskResult {
  return {
    name: "task_001_0",
    wu_name: "task_001",
    project_url: "https://example.com/",
    report_deadline: 1700000000,
    received_time: 1699900000,
    elapsed_time: 3661,
    estimated_cpu_time_remaining: 7200,
    fraction_done: 0.456,
    state: 2,
    scheduler_state: 2,
    active_task_state: 1,
    active_task: true,
    suspended_via_gui: false,
    project_suspended_via_gui: false,
    ready_to_report: false,
    got_server_ack: false,
    plan_class: "",
    resources: "1 CPU",
    version_num: 0,
    slot: -1,
    pid: 0,
    checkpoint_cpu_time: 0,
    current_cpu_time: 0,
    progress_rate: 0,
    working_set_size_smoothed: 0,
    swap_size: 0,
    slot_path: "",
    graphics_exec_path: "",
    web_graphics_url: "",
    remote_desktop_addr: "",
    ...overrides,
  };
}

describe("TasksView", () => {
  beforeEach(() => {
    vi.mocked(invoke).mockReset();
    setActivePinia(createPinia());
  });

  it("shows empty message when no tasks", () => {
    const wrapper = mount(TasksView);
    expect(wrapper.text()).toContain("No tasks");
  });

  it("shows loading message", () => {
    const store = useTasksStore();
    store.loading = true;

    const wrapper = mount(TasksView);
    expect(wrapper.text()).toContain("Loading tasks");
  });

  it("renders task table with data", () => {
    const store = useTasksStore();
    store.tasks = [
      makeTask({ wu_name: "climate_sim_42", fraction_done: 0.75 }),
      makeTask({
        name: "task_002_0",
        wu_name: "protein_fold_99",
        fraction_done: 0.25,
        active_task: false,
        state: 1,
      }),
    ];

    const wrapper = mount(TasksView);
    const rows = wrapper.findAll("tbody tr");
    expect(rows).toHaveLength(2);

    // Active task should be first (sorted by active_task, then fraction_done)
    expect(rows[0].text()).toContain("climate_sim_42");
    expect(rows[0].text()).toContain("75.00%");
    expect(rows[0].text()).toContain("Running");

    expect(rows[1].text()).toContain("protein_fold_99");
    expect(rows[1].text()).toContain("Downloading");
  });

  it("formats elapsed time correctly", () => {
    const store = useTasksStore();
    store.tasks = [makeTask({ elapsed_time: 3661 })]; // 1h 1m 1s

    const wrapper = mount(TasksView);
    expect(wrapper.text()).toContain("01:01:01");
  });

  it("shows error message", () => {
    const store = useTasksStore();
    store.error = "Connection lost";

    const wrapper = mount(TasksView);
    expect(wrapper.text()).toContain("Connection lost");
  });

  it("shows suspended status", () => {
    const store = useTasksStore();
    store.tasks = [makeTask({ suspended_via_gui: true })];

    const wrapper = mount(TasksView);
    expect(wrapper.text()).toContain("Suspended");
  });

  it("shows ready to report status", () => {
    const store = useTasksStore();
    store.tasks = [
      makeTask({ ready_to_report: true, active_task: false, state: 5 }),
    ];

    const wrapper = mount(TasksView);
    expect(wrapper.text()).toContain("Ready to report");
  });

  it("shows action buttons when a task is selected", async () => {
    const store = useTasksStore();
    store.tasks = [makeTask()];

    const wrapper = mount(TasksView);

    // Click a row to select
    await wrapper.find("tbody tr").trigger("click");

    expect(wrapper.text()).toContain("Suspend");
    expect(wrapper.text()).toContain("Abort");
  });

  it("shows Resume label when all selected tasks are suspended", async () => {
    const store = useTasksStore();
    store.tasks = [makeTask({ suspended_via_gui: true })];

    const wrapper = mount(TasksView);
    await wrapper.find("tbody tr").trigger("click");

    expect(wrapper.text()).toContain("Resume");
  });

  it.each([
    { action: "Suspend", suspended: false, message: "Tasks suspended" },
    { action: "Resume", suspended: true, message: "Tasks resumed" },
  ])("reports $action after a refresh", async ({ action, suspended, message }) => {
    const store = useTasksStore();
    store.tasks = [makeTask({ suspended_via_gui: suspended })];
    vi.mocked(invoke)
      .mockResolvedValueOnce(undefined)
      .mockResolvedValueOnce([makeTask({ suspended_via_gui: !suspended })]);

    const wrapper = mount(TasksView);
    await wrapper.get("tbody tr").trigger("click");
    const button = wrapper.get(".drawer-section button");
    expect(button.text()).toBe(action);
    await button.trigger("click");
    await flushPromises();

    expect(invoke).toHaveBeenCalledWith(
      suspended ? "resume_task" : "suspend_task",
      { projectUrl: store.tasks[0].project_url, name: store.tasks[0].name },
    );
    expect(store.tasks[0].suspended_via_gui).toBe(!suspended);
    expect(useToastStore().toasts).toMatchObject([
      { message, type: "success" },
    ]);
  });

  it("leaves already suspended tasks alone when suspending a mixed selection", async () => {
    const store = useTasksStore();
    const paused = makeTask({ name: "paused", suspended_via_gui: true });
    const running = makeTask();
    store.tasks = [paused, running];
    vi.mocked(invoke)
      .mockResolvedValueOnce(undefined)
      .mockResolvedValue([paused, { ...running, suspended_via_gui: true }]);

    const wrapper = mount(TasksView);
    const rows = wrapper.findAll("tbody tr");
    await rows[0].trigger("click");
    await rows[1].trigger("click", { ctrlKey: true });
    const button = wrapper.get(".drawer-section button");
    expect(button.text()).toBe("Suspend");
    await button.trigger("click");
    await flushPromises();

    expect(invoke).not.toHaveBeenCalledWith("resume_task", expect.anything());
    expect(invoke).not.toHaveBeenCalledWith("suspend_task", {
      projectUrl: paused.project_url,
      name: paused.name,
    });
    expect(invoke).toHaveBeenCalledWith("suspend_task", {
      projectUrl: running.project_url,
      name: running.name,
    });
    expect(useToastStore().toasts[0].message).toBe("Tasks suspended");
  });

  it("reports an error when the task RPC fails", async () => {
    useTasksStore().tasks = [makeTask()];
    vi.mocked(invoke).mockRejectedValueOnce(new Error("offline"));

    const wrapper = mount(TasksView);
    await wrapper.get("tbody tr").trigger("click");
    await wrapper.get(".drawer-section button").trigger("click");
    await flushPromises();

    expect(useToastStore().toasts).toMatchObject([{ type: "error" }]);
  });

  it("shows abort confirmation dialog", async () => {
    const store = useTasksStore();
    store.tasks = [makeTask()];

    const wrapper = mount(TasksView);
    await wrapper.find("tbody tr").trigger("click");

    // Click abort button
    await wrapper.find(".btn-danger").trigger("click");
    await wrapper.vm.$nextTick();

    // Dialog is teleported to body
    const body = document.body.textContent ?? "";
    expect(body).toContain("Abort Tasks");
    expect(body).toContain("cannot be undone");
  });

  it("progress bar has ARIA progressbar attributes", () => {
    const store = useTasksStore();
    const projectsStore = useProjectsStore();
    projectsStore.projects = [
      {
        master_url: "https://example.com/",
        project_name: "Climate Model",
      } as never,
    ];
    store.tasks = [
      makeTask({ wu_name: "climate_sim_42", fraction_done: 0.456 }),
    ];

    const wrapper = mount(TasksView);
    const bar = wrapper.find(".progress-bar");
    expect(bar.attributes("role")).toBe("progressbar");
    expect(bar.attributes("aria-valuenow")).toBe("46");
    expect(bar.attributes("aria-valuemin")).toBe("0");
    expect(bar.attributes("aria-valuemax")).toBe("100");
    expect(bar.attributes("aria-label")).toBe("Climate Model");
    expect(bar.attributes("aria-valuetext")).toBe("45.60%");
  });

  it("context menu includes active-only toggle", async () => {
    const store = useTasksStore();
    store.tasks = [makeTask()];

    const wrapper = mount(TasksView);

    // Open context menu via row right-click
    await wrapper.find("tbody tr").trigger("contextmenu");
    await wrapper.vm.$nextTick();

    const menuItems = document.querySelectorAll("[role='menuitem']");
    const activeItem = Array.from(menuItems).find((el) =>
      el.textContent?.includes("Active Tasks Only"),
    );
    expect(activeItem).toBeTruthy();
  });

  it("renders the deadline column with a formatted date", () => {
    const store = useTasksStore();
    // Fixed epoch: 2023-11-14T22:13:20Z — rendered via toLocaleString,
    // whose exact format depends on the JS runtime / locale, so only
    // check that the expected year is shown in the deadline cell.
    store.tasks = [makeTask({ report_deadline: 1700000000 })];

    const wrapper = mount(TasksView);
    const cell = wrapper.find("tbody tr .col-deadline");
    expect(cell.exists()).toBe(true);
    expect(cell.text()).toMatch(/2023/);
  });

  it("shows --- in deadline cell when report_deadline is 0", () => {
    const store = useTasksStore();
    store.tasks = [makeTask({ report_deadline: 0 })];

    const wrapper = mount(TasksView);
    const cell = wrapper.find("tbody tr .col-deadline");
    expect(cell.text()).toBe("---");
  });

  it("opens abort confirmation when Backspace is pressed with selection", async () => {
    const store = useTasksStore();
    store.tasks = [makeTask()];

    const wrapper = mount(TasksView);
    await wrapper.find("tbody tr").trigger("click");

    await wrapper.trigger("keydown", { key: "Backspace" });
    await wrapper.vm.$nextTick();

    const body = document.body.textContent ?? "";
    expect(body).toContain("Abort Tasks");
  });
});
