import { readFileSync } from "node:fs";
import { parse } from "yaml";
import { describe, expect, it } from "vitest";
import { specFilePath } from "./files.ts";

type JsonObject = Record<string, unknown>;
type Service = "learning" | "identity";

const documents: Record<Service, JsonObject> = {
  learning: parse(readFileSync(specFilePath("learning"), "utf8")) as JsonObject,
  identity: parse(readFileSync(specFilePath("identity"), "utf8")) as JsonObject,
};

/** service, method, path, operationId. */
const OPERATIONS: readonly [Service, string, string, string][] = [
  ["learning", "get", "/api/v1/progress/overview", "getProgressOverview"],
  ["learning", "get", "/api/v1/progress/skills/{skill}", "getSkillProgress"],
  ["learning", "get", "/api/v1/progress/grammar", "getGrammarProgress"],
  ["learning", "get", "/api/v1/reports", "listReports"],
  ["learning", "get", "/api/v1/reports/{report_id}", "getReport"],
  ["learning", "get", "/api/v1/progress/export", "exportProgress"],
  ["learning", "get", "/api/v1/errors/export", "exportErrors"],
  ["learning", "get", "/api/v1/streak", "getStreak"],
  ["learning", "get", "/api/v1/rewards", "getRewards"],
  ["learning", "patch", "/api/v1/rewards", "updateRewards"],
  ["learning", "put", "/api/v1/rewards/challenge", "chooseWeeklyChallenge"],
  ["learning", "post", "/api/v1/admin/learning/streak-compensation", "compensateStreak"],
  ["learning", "get", "/api/v1/notifications", "listNotifications"],
  ["learning", "post", "/api/v1/notifications/read", "markNotificationsRead"],
  ["learning", "post", "/api/v1/notifications/{notification_id}/snooze", "snoozeNotification"],
  ["learning", "get", "/api/v1/notifications/settings", "getNotificationSettings"],
  ["learning", "put", "/api/v1/notifications/settings", "saveNotificationSettings"],
  ["learning", "post", "/api/v1/notifications/push-subscriptions", "addPushSubscription"],
  ["learning", "delete", "/api/v1/notifications/push-subscriptions", "removePushSubscription"],
  ["learning", "put", "/api/v1/notifications/channel-order", "setChannelOrder"],
  ["learning", "post", "/api/v1/notifications/test", "testNotification"],
  ["learning", "post", "/api/v1/notifications/telegram-link", "createTelegramLink"],
  ["learning", "delete", "/api/v1/notifications/telegram-link", "removeTelegramLink"],
  ["learning", "post", "/api/v1/notifications/calendar-feed", "createCalendarFeed"],
  ["learning", "delete", "/api/v1/notifications/calendar-feed", "removeCalendarFeed"],
  ["learning", "post", "/api/v1/sync/changes", "pushSyncChanges"],
  ["learning", "get", "/api/v1/sync/changes", "getSyncChanges"],
  ["learning", "get", "/api/v1/sync/pack", "getSyncPack"],
  ["identity", "get", "/api/v1/auth/2fa", "getTwoFactor"],
  ["identity", "post", "/api/v1/auth/2fa/setup", "setupTwoFactor"],
  ["identity", "post", "/api/v1/auth/2fa/verify", "verifyTwoFactor"],
  ["identity", "post", "/api/v1/auth/2fa/recovery", "recoverTwoFactor"],
  ["identity", "post", "/api/v1/auth/step-up", "stepUp"],
  ["identity", "get", "/api/v1/admin/users", "listUsers"],
  ["identity", "get", "/api/v1/admin/users/{user_id}", "getAdminUser"],
  ["identity", "post", "/api/v1/admin/users/{user_id}/lock", "lockUser"],
  ["identity", "post", "/api/v1/admin/users/{user_id}/unlock", "unlockUser"],
  ["identity", "put", "/api/v1/admin/users/{user_id}/roles", "setUserRoles"],
  ["identity", "put", "/api/v1/admin/users/{user_id}/groups", "setUserGroups"],
  ["identity", "get", "/api/v1/admin/groups", "listGroups"],
  ["identity", "post", "/api/v1/admin/groups", "createGroup"],
  ["identity", "patch", "/api/v1/admin/groups/{group_id}", "updateGroup"],
  ["identity", "delete", "/api/v1/admin/groups/{group_id}", "deleteGroup"],
  ["identity", "get", "/internal/v1/users/{user_id}/limits", "getUserLimits"],
];

function isObject(value: unknown): value is JsonObject {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function at(value: unknown, ...keys: string[]): unknown {
  return keys.reduce<unknown>((node, key) => (isObject(node) ? node[key] : undefined), value);
}

function resolve(service: Service, value: unknown): unknown {
  const ref = at(value, "$ref");
  return typeof ref === "string"
    ? at(documents[service], ...ref.replace(/^#\//, "").split("/"))
    : value;
}

function operationById(id: string): { service: Service; node: unknown } {
  const found = OPERATIONS.find(([, , , operationId]) => operationId === id);
  if (found === undefined) {
    throw new Error(`unknown operation ${id}`);
  }
  const [service, method, path] = found;
  return { service, node: at(documents[service], "paths", path, method) };
}

function schema(service: Service, name: string): unknown {
  return at(documents[service], "components", "schemas", name);
}

function problemExamples(id: string, status: string): string[] {
  const { service, node } = operationById(id);
  const response = resolve(service, at(node, "responses", status));
  const examples = at(response, "content", "application/problem+json", "examples");
  return Object.keys(isObject(examples) ? examples : {});
}

/** Where a schema (or anything it refers to) declares a `default`. */
function defaultsIn(
  service: Service,
  node: unknown,
  where: string,
  seen = new Set<unknown>(),
): string[] {
  const target = resolve(service, node);
  if (Array.isArray(target)) {
    return (target as unknown[]).flatMap((item, index) =>
      defaultsIn(service, item, `${where}/${String(index)}`, seen),
    );
  }
  if (!isObject(target) || seen.has(target)) {
    return [];
  }
  seen.add(target);
  return Object.entries(target).flatMap(([key, value]) => {
    if (key === "example" || key === "examples") {
      return [];
    }
    // A property may itself be called `default`, so only the schema keyword counts.
    if (key === "properties" && isObject(value)) {
      return Object.entries(value).flatMap(([name, child]) =>
        defaultsIn(service, child, `${where}/${name}`, seen),
      );
    }
    return key === "default" ? [where] : defaultsIn(service, value, `${where}/${key}`, seen);
  });
}

describe("slice 5 contract", () => {
  it("t501_slice_5_operations_are_in_the_contract", () => {
    const found = OPERATIONS.map(([service, method, path]) => [
      service,
      method,
      path,
      at(documents[service], "paths", path, method, "operationId"),
    ]);

    expect(found).toEqual(OPERATIONS);
    expect(found).toHaveLength(44);
  });

  it("t501_dangerous_admin_calls_need_step_up", () => {
    for (const id of ["compensateStreak", "lockUser", "unlockUser", "setUserRoles"]) {
      const { service, node } = operationById(id);
      const parameters = ((at(node, "parameters") ?? []) as unknown[]).map((entry) =>
        resolve(service, entry),
      );
      const stepUp = parameters.find((parameter) => at(parameter, "name") === "X-Step-Up");

      expect(at(stepUp, "in"), id).toBe("header");
      expect(at(stepUp, "required"), id).toBe(true);
      expect(problemExamples(id, "403"), id).toContain("STEP_UP_REQUIRED");
    }
  });

  it("t501_admin_user_views_carry_no_learner_content", () => {
    const listed = [
      "id",
      "email",
      "display_name",
      "account_type",
      "roles",
      "groups",
      "locked",
      "created_at",
      "last_seen_at",
    ];
    const views = {
      AdminUser: listed,
      AdminUserDetail: [...listed, "devices", "two_factor_enabled", "locked_reason"],
    };

    for (const [name, properties] of Object.entries(views)) {
      const view = schema("identity", name);
      const found = Object.keys(at(view, "properties") ?? {});

      expect(at(view, "additionalProperties"), name).toBe(false);
      expect(found.sort(), name).toEqual([...properties].sort());
      expect([...(at(view, "required") as string[])].sort(), name).toEqual([...properties].sort());
    }
  });

  it("t501_offline_reads_lock_during_an_exam", () => {
    for (const id of ["getSyncPack", "getSyncChanges", "pushSyncChanges"]) {
      expect(problemExamples(id, "409"), id).toContain("EXAM_IN_PROGRESS");
    }
  });

  it("t501_sync_ops_carry_an_op_id_and_a_time", () => {
    const variants = (at(schema("learning", "SyncOp"), "oneOf") ?? []) as unknown[];
    const found = variants.map((variant) => resolve("learning", variant));

    expect(found.map((variant) => at(variant, "properties", "op", "const"))).toEqual([
      "card_create",
      "card_edit",
      "card_delete",
      "grammar_answer",
    ]);
    for (const variant of found) {
      expect(at(variant, "required")).toEqual(expect.arrayContaining(["op", "op_id", "at"]));
      expect(at(variant, "properties", "op_id", "format")).toBe("uuid");
      expect(at(variant, "properties", "at", "format")).toBe("date-time");
      expect(at(variant, "additionalProperties")).toBe(false);
    }
  });

  it("f13_r01_both_sync_calls_take_the_device_clock", () => {
    const push = at(
      operationById("pushSyncChanges").node,
      "requestBody",
      "content",
      "application/json",
      "schema",
    );
    const reviews = schema("learning", "SyncReviewsRequest");

    for (const body of [push, reviews]) {
      expect(resolve("learning", at(body, "properties", "sent_at"))).toBe(
        schema("learning", "SentAt"),
      );
      expect(at(body, "required")).not.toContain("sent_at");
    }
  });

  it("t501_email_is_not_a_reminder_channel", () => {
    const channels = ["inbox", "push", "telegram", "calendar"];

    expect(at(schema("learning", "Channel"), "enum")).toEqual(channels);
    expect(
      Object.keys(
        (at(
          schema("learning", "NotificationGroupSetting"),
          "properties",
          "channels",
          "properties",
        ) ?? {}) as JsonObject,
      ),
    ).toEqual(channels);
  });

  it("t501_a_card_made_offline_has_the_client_id", () => {
    const create = schema("learning", "SyncCardCreate");

    expect(at(create, "required")).toContain("card_id");
    expect(at(create, "properties", "card_id", "format")).toBe("uuid");
  });

  it("t501_sync_result_names_merged_cards", () => {
    const result = schema("learning", "SyncResult");
    const merged = at(result, "properties", "merged", "items");

    expect(at(result, "required")).toContain("merged");
    expect(at(merged, "required")).toEqual(["op_id", "card_id", "merged_into"]);
    for (const name of ["op_id", "card_id", "merged_into"]) {
      expect(at(merged, "properties", name, "format"), name).toBe("uuid");
    }
  });

  it("t501_deleting_a_merged_duplicate_keeps_the_old_card", () => {
    const description = at(
      schema("learning", "SyncResult"),
      "properties",
      "merged",
      "description",
    ) as string;

    expect(description).toContain(
      "Later `card_edit` ops that name `card_id` apply to `merged_into`",
    );
    expect(description).toContain("A later `card_delete` that names it deletes nothing");
    expect(description).toContain("the op is in `applied`");
    expect(description).not.toContain("Later ops");
  });

  it("t501_every_sync_op_of_the_example_is_answered_once", () => {
    const { node } = operationById("pushSyncChanges");
    const sent = at(node, "requestBody", "content", "application/json", "example", "ops");
    const answer = at(node, "responses", "200", "content", "application/json", "example");
    const answered = [
      ...(at(answer, "applied") as string[]),
      ...(at(answer, "duplicates") as string[]),
      ...(at(answer, "rejected") as unknown[]).map((entry) => at(entry, "op_id")),
    ];

    expect([...answered].sort()).toEqual((sent as unknown[]).map((op) => at(op, "op_id")).sort());
  });

  it("t501_report_errors_allow_listening_patterns", () => {
    const code = at(
      schema("learning", "Report"),
      "properties",
      "top_errors",
      "items",
      "properties",
      "code",
    );

    expect(at(code, "$ref")).toBe("#/components/schemas/PatternCode");
  });

  it("t501_account_alert_params_carry_the_event_fields", () => {
    const params = at(schema("learning", "Notification"), "properties", "params", "properties");

    expect(at(params, "level", "type")).toBe("string");
    expect(at(params, "level", "enum")).toBeUndefined();
    for (const level of ["warn70", "warn90", "exhausted", "rejected", "no_standby"]) {
      expect(at(params, "level", "description")).toContain(level);
    }
    expect(at(params, "provider", "type")).toBe("string");
    expect(at(params, "on_standby", "type")).toBe("boolean");
  });

  it("t501_notification_settings_suggest_a_reminder_time", () => {
    const settings = schema("learning", "NotificationSettings");

    expect(at(settings, "required")).toContain("suggested_reminder_time");
    expect(at(settings, "properties", "suggested_reminder_time", "type")).toEqual([
      "string",
      "null",
    ]);
    for (const id of ["getNotificationSettings", "saveNotificationSettings", "setChannelOrder"]) {
      const { node } = operationById(id);
      const example = at(node, "responses", "200", "content", "application/json", "example");

      expect(Object.keys(example as JsonObject), id).toContain("suggested_reminder_time");
    }
  });

  it("t501_step_up_can_be_refused", () => {
    const { node } = operationById("stepUp");

    expect(at(node, "responses", "403", "$ref")).toBe("#/components/responses/Forbidden");
  });

  it("t501_no_request_field_has_a_default", () => {
    const bodies = OPERATIONS.filter(([service, method, path]) =>
      at(documents[service], "paths", path, method, "requestBody"),
    );

    expect(bodies).toHaveLength(19);
    expect(
      bodies.flatMap(([service, method, path, id]) =>
        defaultsIn(
          service,
          at(
            documents[service],
            "paths",
            path,
            method,
            "requestBody",
            "content",
            "application/json",
            "schema",
          ),
          id,
        ),
      ),
    ).toEqual([]);
  });
});
