import type { MissionStarter } from '@teammate/mission-store'
import type { CodexMissionStartRequest, CodexMissionStartResponse, MissionMode, MissionReadResponse, PublicModel, PublicRecoveredMission, PublicRoutine, RoutineRunResponse, TeammateListResponse, TeammateRoute } from '../shared/ipc.js'
import type { PublicBackgroundRun } from '../shared/background.js'
import type { MissionRuntimeId } from '@teammate/runtime-adapters'
import { carryOnReason, cutOffMidTurn, type CarryOnReason, type CarryOnResponse, type CarryOnRoute } from '../shared/carry-on.js'
import { joinMessageFragments } from '../shared/messageFragments.js'
import { unwrapProtocolTags } from '../shared/protocolTags.js'
import { decisionReply, parseDecision, type DecisionRequest } from '../shared/decision.js'
import { mcpText, type McpToolResult } from './locust-mcp-host.js'
import { conversationFolder } from './conversation-folder.js'
import { randomUUID } from 'node:crypto'
import type { AppMessageQueue } from './app-message-queue.js'
import { steeredBefore, unconfirmedBefore, type MidTurnSender } from './mid-turn.js'

/** A routine step in flight, as the routine runner reports it. */
export interface McpRoutineStep {
  readonly routineId: string
  readonly teammateId: string
  readonly step: number
  readonly of: number
  readonly missionId: string
}

/** Modes that change nothing: a routine made only of these may run from outside with the switch off. */
const READ_ONLY: ReadonlySet<MissionMode> = new Set(['ask', 'plan'])
/** The words Locust's own mode control uses, for a sentence a person may read. */
const MODE_NAME: Readonly<Record<MissionMode, string>> = { ask: 'Ask', plan: 'Plan', 'accept-edits': 'Edit', 'approve-each': 'Approve each action', auto: 'Auto' }

/** Only adapters to the window's existing roster, start and ledger readers. */
/** Why a turn that ended can be carried on to another agent, as its card says it (main/carry-on.ts, stoppedFor). */
/** Or, for a turn the caller knows is not running, that Locust closed under it (0.882). */
const stoppedReason = (turn: PublicRecoveredMission): CarryOnReason | 'cut-off' | undefined =>
  turn.phase === 'completed' || turn.phase === 'cancelled' ? undefined : carryOnReason(turn.events) ?? (cutOffMidTurn(turn) ? 'cut-off' : undefined)

/** The longest read_reply waits for an answer when asked to. */
export const MCP_WAIT_LIMIT_S = 20

/** Why an app cannot continue a conversation with no teammate: started without one, or its teammate removed. */
/*
 * A CONVERSATION WITH NO TEAMMATE (0.878; Colin, 17 Nov: "Can we make it so you can interact with conversations?").
 * One the person started without a teammate, or whose teammate was removed, used to be refused here (NO_TEAMMATE,
 * 0.877.2). It is continued now as the person's own window continues it: on the conversation's own agent and model,
 * belonging to nobody, by the same rules as a teammate's -- Ask, or the conversation's own mode when the person has
 * turned on "Use each teammate's own mode" -- and only where the app may see it at all.
 */

export function createLocustMcpTools(options: {
  readonly teammates: () => Promise<TeammateListResponse>
  readonly busy: (teammateId: string) => boolean
  readonly start: (request: CodexMissionStartRequest, origin: MissionStarter) => Promise<CodexMissionStartResponse>
  readonly read: (missionId: string) => Promise<MissionReadResponse>
  readonly newest: (missionId: string) => Promise<string>
  readonly owner: (missionId: string) => Promise<string | undefined>
  readonly live: (missionId: string) => boolean
  readonly background: () => Promise<readonly PublicBackgroundRun[]>
  /**
   * The person's switch in Settings: the teammate's own mode instead of Ask. Read on every turn. Since 0.869 it also
   * lets the app NAME the mode and folder for a turn (`appChooses` below), on the servers that pass `checkFolder`.
   */
  readonly ownMode?: () => boolean
  /**
   * Whether this server's apps may name a turn's mode and folder (0.869), when the switch above is on. Off for a voice
   * call's Codex, whose `mode` and `folder` are refused in words.
   */
  readonly appChooses?: boolean
  /** A folder the app names (0.869), checked by the host: the full path it resolves to, or why it is refused. */
  readonly checkFolder?: (path: string) => Promise<{ readonly path: string } | { readonly refused: string }>
  /** Who a conversation started here is recorded as started by: another app, or a voice call's Codex (0.739). */
  readonly origin?: MissionStarter
  /** A card of this turn is waiting in Locust's window. */
  readonly waiting?: (missionId: string) => boolean
  /**
   * The one conversation a voice call with a teammate may continue (0.746): the person pressed Talk in it, so its
   * asks are theirs. Undefined outside a call, and for every other server: nothing else is continued from here.
   */
  readonly here?: () => string | undefined
  /*
   * ROUTINES (0.704, Colin: "would be sick if we could actually integrate
   * workflows from here"). The routine runner's own run path -- the one Run
   * on a routine card takes -- so every check it makes still holds.
   */
  readonly routines?: () => Promise<readonly PublicRoutine[]>
  readonly runRoutine?: (routineId: string, values: Readonly<Record<string, string>> | undefined) => Promise<RoutineRunResponse>
  readonly routineSteps?: () => readonly McpRoutineStep[]
  /** The newest step a routine started, kept as each one starts, so a step that ended between two reads is not missed. */
  readonly routineLastStep?: (routineId: string) => string | undefined
  /**
   * THE MODELS A TURN MAY ASK FOR (0.842). The window's own catalog, after the organization's policy: a model and
   * effort another app names are checked against what the teammate's AI agent offers here, and nothing else.
   * Undefined for a server that does not offer the choice (a voice call's).
   */
  readonly models?: () => Promise<readonly PublicModel[]>
  /**
   * THE FOLDER A TURN WORKS IN (0.842), by its name alone: a turn runs in the folder Locust has open, which the other
   * app could not see. Colin's Duet asked for a change to Locust's code, and the turn ran in another project.
   */
  readonly folder?: () => string | undefined
  readonly turnFolder?: (missionId: string) => Promise<string | undefined>
  readonly followUpRoute?: (missionId: string) => Promise<Partial<CodexMissionStartRequest> | undefined>
  /**
   * STOPPING A TURN IT STARTED (0.842), by the turn's run id: the window's own Stop. Colin's Duet started a turn in
   * Auto that went the wrong way, and only he could stop it. Undefined for a server that does not offer it.
   */
  readonly cancel?: (runId: string) => boolean
  /**
   * THE PERSON'S CONVERSATIONS (0.842, Colin: "can duet start or look at active chats as well? like if a chat hits
   * limit can she start it up with a new model?"). The person's switch, read on every call and off until turned on:
   * on, an app lists, reads, continues, stops and carries on any conversation in the open folder, by the same rules
   * as its own -- Ask unless each teammate's own mode is on, never higher, and approvals answered only in Locust (a question card, since 0.878, by answer_question too).
   */
  readonly seeAll?: () => boolean
  /** The newest turn of each recent conversation in the open folder, newest first. */
  readonly conversations?: () => Promise<readonly PublicRecoveredMission[]>
  /** Locust's own carry-on, the stopped turn's card press (main/carry-on.ts): it re-checks why the turn stopped. */
  readonly carryOn?: (missionId: string, route: CarryOnRoute, also?: { readonly cutOff?: boolean; readonly message?: string }) => Promise<CarryOnResponse>
  /**
   * WHAT LOCUST LAST READ OF EACH AGENT'S USAGE (0.882): the window's own readings, each with the run it came from, and
   * the agents at their limit now. An app driving several turns moves work before an account runs out, not after.
   */
  readonly usage?: () => Promise<{ readonly windows: Readonly<Record<string, string>>; readonly atLimit: Readonly<Record<string, string>> }>
  /**
   * A TEAMMATE'S OWN MODEL, SET FROM AN APP (0.882; Colin, 22 Nov, of the MCP list: "I don't see why we can't do all of
   * those"). Only while the person has turned on both "Let apps see your conversations" and "Use each teammate's own
   * mode", only a model the teammate's agent offers here, and through the window's own route store and policy check:
   * the reason or undefined when saved. Before this, a saved route was never changed from here.
   */
  readonly saveModel?: (teammateId: string, route: TeammateRoute) => Promise<string | undefined>
  /** How a read_reply that was asked to wait sleeps between looks; tests pass one that does not. */
  readonly pause?: (ms: number) => Promise<void>
  /**
   * A MESSAGE WHILE IT WORKS (mid-turn.ts): handed to the running turn where its runtime takes one at its next step.
   * `refused` means nothing was handed over. `unconfirmed`: handed over, and the turn did not say in time whether it
   * took it, so it is never queued as well (review 13 Dec 2026, E1).
   */
  readonly steer?: (missionId: string, message: { readonly text: string; readonly from: MidTurnSender; readonly messageId: string }) => Promise<'steered' | 'already' | 'unconfirmed' | 'refused'>
  /** Where a message waits for the turn to end when it cannot be handed over; drained by `drain` as runs end. */
  readonly appQueue?: AppMessageQueue
  /** Records in the running turn that a message waits behind it. */
  readonly noteQueued?: (missionId: string, message: { readonly text: string; readonly from: MidTurnSender; readonly messageId: string; readonly position: number }) => boolean
  /** Tells the window the app queue changed, so it can show what waits. */
  readonly queueChanged?: () => void
}) {
  const pause = options.pause ?? ((ms: number) => new Promise<void>(done => setTimeout(done, ms)))
  const starting = new Set<string>()
  // The routines this server started. Their status is readable here; a person's own runs are not.
  const routinesStartedHere = new Set<string>()
  const text = (value: unknown, max = 200): value is string => typeof value === 'string' && value.trim().length > 0 && value.length <= max && !value.includes('\0')
  /*
   * A SHORT ID (0.882): the first eight or more characters of an id list_conversations gave, with or without "mission_",
   * as people and apps copy them. Only one conversation may match; the access rules below apply as to the whole id.
   */
  const whole = async (id: string): Promise<string> => {
    const short = /^(?:mission_)?([0-9a-f-]{8,35})$/.exec(id)?.[1]
    if (short === undefined || options.conversations === undefined) return id
    const matches = (await options.conversations().catch(() => [] as readonly PublicRecoveredMission[])).filter(turn => turn.missionId.startsWith(`mission_${short}`))
    return matches.length === 1 ? matches[0]!.missionId : id
  }
  const lookup = async (asked: string) => {
    let root = await options.read(asked)
    const id = root.ok ? asked : await whole(asked)
    if (!root.ok && id !== asked) root = await options.read(id)
    if (!root.ok) return undefined
    if (root.data.mission.startedBy?.kind !== 'mcp' && options.seeAll?.() !== true && (options.here?.() === undefined || options.here() !== id)) return undefined
    const newest = await options.newest(id)
    const read = newest === id ? root : await options.read(newest)
    return read.ok ? read.data.mission : undefined
  }
  /*
   * Ask unless the person turned on "each teammate's own mode" (0.703); then
   * the mode saved on the teammate in Locust -- never one the other app names.
   * Auto is still refused on the host's one path unless Settings allows it,
   * and approval cards still go only to Locust's window.
   */
  const modeOf = async (teammateId: string | undefined, previous?: PublicRecoveredMission): Promise<MissionMode> => {
    if (options.ownMode?.() !== true) return 'ask'
    // A follow-up keeps the CONVERSATION's mode (0.869): Colin set two app-started conversations to Auto in Locust,
    // and the app's next turns ran in the teammate's saved Edit, "Operation not permitted".
    if (previous?.mode !== undefined) return previous.mode
    if (teammateId === undefined) return 'ask'
    const list = await options.teammates()
    return (list.ok ? list.data.teammates.find(t => t.teammateId === teammateId)?.route?.mode : undefined) ?? 'ask'
  }
  /** Whether this server lets the app name a turn's mode and folder: the person's switch, where folders are checked. */
  const appChooses = (): boolean => options.ownMode?.() === true && options.appChooses === true
  /** A teammate's saved route, from the roster. */
  const routeOf = async (teammateId: string): Promise<TeammateRoute | undefined> => {
    const list = await options.teammates()
    return list.ok ? list.data.teammates.find(t => t.teammateId === teammateId)?.route : undefined
  }
  /** The models the teammate's AI agent offers here, with the efforts each takes. */
  const modelsFor = async (route: TeammateRoute): Promise<readonly PublicModel[]> =>
    (await options.models?.().catch(() => [] as readonly PublicModel[]) ?? []).filter(model => model.runtime === route.runtime && model.own !== true)
  const efforts = (model: PublicModel): readonly string[] => [...new Set([...model.supportedEfforts, ...Object.keys(model.variants ?? {})])]
  /**
   * A MODEL AND EFFORT FOR THIS TURN ALONE (0.842; Colin's Duet asked for it: "run this on model X at high effort").
   * Only on the teammate's own AI agent and account, only a model and effort that agent offers here, and never the
   * mode: that stays Ask, or the teammate's own when the person said so. The saved route is not changed.
   */
  const choiceOf = async (teammateId: string | undefined, args: Record<string, unknown>, previous?: PublicRecoveredMission, alone?: MissionRuntimeId): Promise<Partial<CodexMissionStartRequest> | string | undefined> => {
    // A conversation with no teammate (0.879) always names its agent; left alone, the account's default model.
    if (args.model === undefined && args.effort === undefined) return alone === undefined ? undefined : { runtime: alone }
    if (options.models === undefined) return 'This server does not take a model or effort. Leave them out to use the teammate’s own.'
    if ((args.model !== undefined && !text(args.model)) || (args.effort !== undefined && !text(args.effort, 40))) return 'model and effort are short text: use the ids list_models gives.'
    if (alone !== undefined && args.model === undefined) return `With no teammate, ${alone} runs on its account’s default model, whose efforts Locust cannot name: give a model too, from list_models.`
    const route: TeammateRoute | undefined = alone !== undefined ? { runtime: alone, model: '', mode: 'ask' } : previous?.runtime !== undefined ? { runtime: previous.runtime, model: previous.model, mode: previous.mode ?? 'ask' } : teammateId === undefined ? undefined : await routeOf(teammateId)
    if (route === undefined) return 'That teammate has no AI agent set up yet. Choose one for it in Locust first.'
    const offered = await modelsFor(route)
    const asked = typeof args.model === 'string' ? args.model.trim().toLowerCase() : route.model.toLowerCase()
    const model = offered.find(one => one.id.toLowerCase() === asked || one.displayName.toLowerCase() === asked || Object.values(one.variants ?? {}).some(id => id.toLowerCase() === asked))
    if (model === undefined) {
      if (args.model === undefined) return 'The teammate runs on its account’s default model, whose efforts Locust cannot name: give a model too, from list_models.'
      return alone !== undefined ? `That model is not one ${route.runtime} offers in this Locust. Ask list_models with no teammate for its choices.` : `That model is not one ${route.runtime} offers in this Locust. Ask list_models for this teammate’s choices.`
    }
    const effort = typeof args.effort === 'string' ? args.effort.trim().toLowerCase() : undefined
    if (effort !== undefined && !efforts(model).includes(effort)) {
      return efforts(model).length === 0 ? `${model.displayName} takes no effort level here: leave effort out.` : `${model.displayName} takes these efforts here: ${efforts(model).join(', ')}.`
    }
    // The saved effort goes with a model asked for alone, when that model takes it.
    const kept = effort ?? (route.effort !== undefined && efforts(model).includes(route.effort) ? route.effort : undefined)
    return { runtime: route.runtime, model: model.id, ...(kept === undefined ? {} : { effort: kept }), ...(route.account === undefined ? {} : { account: route.account }), ...(teammateId === undefined ? {} : { routeOverrideFor: teammateId }) }
  }
  /** Answers `started` gave because something else was running: the drain keeps those rows waiting. */
  const busyRefusals = new WeakSet<McpToolResult>()
  const started = async (request: Pick<CodexMissionStartRequest, 'prompt' | 'teammateId' | 'followUpOf'>, conversation?: string, args: Record<string, unknown> = {}, previous?: PublicRecoveredMission, alone?: MissionRuntimeId): Promise<McpToolResult> => {
    // This is the only request shape that can reach the start path. A saved route is never changed from here.
    const choice = await choiceOf(request.teammateId, args, previous, alone)
    if (typeof choice === 'string') return mcpText(`${choice} Nothing was started.`, true)
    /*
     * THE APP CHOOSES, HONESTLY (0.869; Colin: "mcp should allow main agent to choose perms honestly"). With the
     * person's switch on, the app may name the mode and the folder for a turn; the reply says exactly what was used,
     * the turn is recorded as started by an app in that mode and folder, Auto is still refused unless Locust's Settings
     * allow it, and every approval card still goes only to Locust's window. With the switch off, naming either is
     * refused in words rather than silently ignored.
     */
    const named = args.mode !== undefined || args.folder !== undefined
    if (named && !appChooses()) {
      return mcpText(options.appChooses !== true
        ? 'This server does not take a mode or folder. Leave them out. Nothing was started.'
        : 'Choosing the mode or folder is off: the person can turn on "Use each teammate\'s own mode" in Locust\'s Settings. Leave mode and folder out to run in Ask. Nothing was started.', true)
    }
    if (args.mode !== undefined && (typeof args.mode !== 'string' || !(args.mode in MODE_NAME))) {
      return mcpText(`mode is one of: ${Object.keys(MODE_NAME).join(', ')}. Nothing was started.`, true)
    }
    let folder: string | undefined
    if (args.folder !== undefined) {
      if (options.checkFolder === undefined) return mcpText('This server does not take a folder. Leave it out. Nothing was started.', true)
      if (!text(args.folder, 1_000)) return mcpText('folder is a full path to a folder on this computer. Nothing was started.', true)
      const checked = await options.checkFolder!(args.folder)
      if ('refused' in checked) return mcpText(`${checked.refused} Nothing was started.`, true)
      folder = checked.path
    } else if (conversationFolder(previous?.startedBy) !== undefined && options.checkFolder !== undefined) {
      // A follow-up stays in the folder its conversation was started in -- through a carried-on turn too (0.872) --
      // checked again: it may be gone.
      const was = conversationFolder(previous?.startedBy)!
      const checked = await options.checkFolder(was)
      if ('refused' in checked) return mcpText(`This conversation worked in ${was}: ${checked.refused} Name another folder. Nothing was started.`, true)
      folder = checked.path
    }
    // READ ONLY, ASKED FOR (0.842): an app may always step a turn DOWN to Ask.
    const mode: MissionMode = args.read_only === true ? 'ask' : typeof args.mode === 'string' ? args.mode as MissionMode : await modeOf(request.teammateId, previous)
    const origin: MissionStarter = { ...(options.origin ?? { kind: 'mcp' }), ...(folder === undefined ? {} : { folder }) } as MissionStarter
    const kept = previous?.runtime === undefined ? undefined : (await options.followUpRoute?.(previous.missionId)) ?? { runtime: previous.runtime, model: previous.model }
    const result = await options.start({ ...request, ...kept, ...(kept === undefined || request.teammateId === undefined ? {} : { routeOverrideFor: request.teammateId }), ...choice, mode, keepSavedRoute: true } as CodexMissionStartRequest, origin)
    const shown = result.ok ? await options.turnFolder?.(result.data.missionId) ?? folder ?? options.folder?.() : undefined
    if (!result.ok) {
      const refused = mcpText(result.error.message, true)
      // Busy, not refused: a message the app queued waits for the next turn's end instead of being held.
      if (result.error.code === 'RUN_ALREADY_ACTIVE') busyRefusals.add(refused)
      return refused
    }
    /*
     * WHAT RAN, NOT WHAT WAS ASKED (0.872). The host decides the mode a turn really runs in -- a question to Scout is
     * always Ask -- and its receipt says so. The reply used to echo the app's own mode back, so a turn held in Ask
     * was reported as Auto (found 9 Nov handing Scout a review). When the two differ, the reply names both.
     */
    const ran: MissionMode = result.data.mode ?? mode
    return mcpText(JSON.stringify({ conversation_id: conversation ?? result.data.missionId, ...(result.data.runtime === undefined ? {} : { runtime: result.data.runtime }), mode: ran, ...(ran === mode ? {} : { mode_asked: mode }), ...((result.data.model ?? choice?.model) === undefined ? {} : { model: result.data.model ?? choice?.model }), ...(choice?.effort === undefined ? {} : { effort: choice.effort }), ...(shown === undefined ? {} : { folder: shown }) }))
  }
  /*
   * A QUESTION CARD, FOR AN APP TOO (0.878). A finished turn that ends asking the person to choose (`<locust-ask>`, the
   * card under the answer in Locust) says so here: the question and its numbered options, which answer_question takes.
   * Its words were already in the answer as prose; an app can now answer it as the card's press does.
   */
  const questionOf = (mission: PublicRecoveredMission): DecisionRequest | undefined => {
    if (mission.phase !== 'completed') return undefined
    const joined = joinMessageFragments(mission.events)
    const final = joined.findLast(e => e.type === 'message.delta' && e.payload.final)
    return final?.type === 'message.delta' ? parseDecision(final.payload.text) : undefined
  }
  /*
   * THE WORDS IN BOTH PARTS (0.882). A client that reads structuredContent shows it in place of the text: Claude Code
   * read every finished answer as {"status":"done",...} and nothing else (found 22 Nov driving lanes, a whole night of
   * answers read from the ledger files instead). The same words ride in `message`.
   */
  const withStatus = async (result: McpToolResult, mission: PublicRecoveredMission): Promise<McpToolResult> => ({
    ...result,
    structuredContent: {
      message: result.content.map(part => part.text).join('\n'),
      status: options.live(mission.missionId) ? (options.waiting?.(mission.missionId) === true ? 'waiting_for_person' : 'working')
        : mission.phase === 'completed' ? 'done' : mission.phase === 'failed' ? 'failed' : 'stopped',
      runtime: mission.runtime ?? null, model: mission.model ?? null,
      folder: await options.turnFolder?.(mission.missionId) ?? conversationFolder(mission.startedBy) ?? null,
      can_carry_on: !options.live(mission.missionId) && stoppedReason(mission) !== undefined,
      ...(() => {
        const asked = options.live(mission.missionId) ? undefined : questionOf(mission)
        return asked === undefined ? {} : { question: { text: asked.question, options: asked.options.map((option, index) => ({ number: index + 1, label: option.label, ...(option.note === undefined ? {} : { note: option.note }) })) } }
      })()
    }
  })
  /** A finished turn's answer, or Locust's own words for why there is none. */
  const answerOf = (mission: PublicRecoveredMission): McpToolResult => {
    const failed = mission.events.findLast(e => e.type === 'run.failed')
    if (mission.phase === 'failed') return mcpText(mission.hostFailureMessage ?? (failed?.type === 'run.failed' ? failed.payload.message : 'The AI agent ended without an answer.'), true)
    if (mission.phase !== 'completed') {
      return mcpText(cutOffMidTurn(mission) && !options.live(mission.missionId)
        ? 'Locust closed while this turn was working, so it never finished. carry_on picks it up again from the recorded work, on this agent or another.'
        : 'The run was interrupted or stopped before it finished.', true)
    }
    const joined = joinMessageFragments(mission.events)
    const finalAt = joined.findLastIndex(e => e.type === 'message.delta' && e.payload.final)
    const final = finalAt < 0 ? undefined : joined[finalAt]
    /*
     * WHY IT STOPPED, TOLD TO THE APP TOO (0.871). A turn can end because Locust refused something the agent tried --
     * Antigravity in Ask running a command to read a file -- and its last words are then only "I will read the three
     * files". The window shows Locust's warning under them; an app read only the half sentence and could not tell the
     * turn had stopped short (found 8 Nov, handing Argon a review over MCP). Warnings after the last answer ride along.
     */
    // Joining rebuilds a split answer as a new event, so find its LAST fragment in the record by its item.
    const item = final?.type === 'message.delta' ? final.payload.itemId : undefined
    const lastPiece = item === undefined ? -1 : mission.events.findLastIndex(e => e.type === 'message.delta' && e.payload.itemId === item)
    const after = mission.events.slice(lastPiece + 1)
    const warned = [...new Set(after.flatMap(e => e.type === 'adapter.diagnostic' && (e.payload.level === 'warning' || e.payload.level === 'error') ? [e.payload.message] : []))]
    const text = final?.type === 'message.delta' ? unwrapProtocolTags(final.payload.text) : 'The AI agent finished without a text answer.'
    return mcpText(warned.length === 0 ? text : `${text}\n\nLocust: ${warned.join(' ')}`)
  }
  /*
   * The mode each step runs in, as the runner decides it: the routine's saved
   * mode for its own teammate's steps, and a step handed to another teammate
   * runs on THAT teammate's route (routine-runner.ts, 0.435).
   */
  const stepModes = (routine: PublicRoutine, team: TeammateListResponse): readonly MissionMode[] =>
    routine.steps.map((_, index) => {
      const owner = routine.handOffs?.[index]?.teammateId ?? routine.teammateId
      if (owner === routine.teammateId) return routine.route.mode
      return (team.ok ? team.data.teammates.find(t => t.teammateId === owner)?.route?.mode : undefined) ?? 'ask'
    })
  const findRoutine = async (given: unknown): Promise<PublicRoutine | string> => {
    if (options.routines === undefined) return 'This Locust does not offer routines to other apps.'
    if (!text(given)) return 'Name a routine by its id or name from list_routines.'
    const all = await options.routines()
    const matches = all.filter(r => r.routineId === given || r.name.toLowerCase() === given.toLowerCase())
    return matches.length === 1 ? matches[0]! : 'That routine could not be identified. Use its id from list_routines.'
  }
  const from: MidTurnSender = { kind: 'app' }
  /*
   * SENT WHILE IT WORKS (mid-turn.ts). Handed to the running turn where its runtime takes a message at its next step;
   * otherwise queued, to go as the next turn once this one completes. The app's message_id makes a retry the same
   * message: one already given is found in the turn's record, one already queued in the queue, and neither is sent
   * again. Without an id, each call is a new message.
   */
  /** Turns a message was just queued behind, looked at again when send_message lets its claim go. */
  const drainAfter = new Set<string>()
  const steeredMessage = (messageId: string): McpToolResult => ({ ...mcpText('It was working, so your message was given to its running turn: it sees it at its next step, without stopping. read_reply for the answer.'), structuredContent: { status: 'steered', message_id: messageId } })
  // Handed to the turn, which did not say in time whether it took it: never queued as well (review 13 Dec 2026, E1).
  const unconfirmedMessage = (messageId: string): McpToolResult => ({ ...mcpText('Locust handed your message to its running turn and heard nothing back in time, so it may still take it and it was not queued as well. read_reply before sending it again.'), structuredContent: { status: 'unconfirmed', message_id: messageId } })
  /** A retry of a message the turn was handed, answered from the turn's record: never sent twice. */
  const givenBefore = (mission: PublicRecoveredMission, messageId: string): McpToolResult | undefined =>
    steeredBefore(mission.events, messageId) ? steeredMessage(messageId)
      : unconfirmedBefore(mission.events, messageId) ? unconfirmedMessage(messageId)
        : undefined
  const whileWorking = async (id: string, mission: PublicRecoveredMission, args: Record<string, unknown>): Promise<McpToolResult> => {
    if (!text(args.message, 8_000)) return mcpText('Give a message of up to 8,000 characters. Nothing was sent.', true)
    if (args.message_id !== undefined && !text(args.message_id, 200)) return mcpText('message_id is short text of your own, up to 200 characters. Nothing was sent.', true)
    const messageId = typeof args.message_id === 'string' ? args.message_id.trim() : randomUUID()
    const queuedMessage = (position: number): McpToolResult => ({ ...mcpText(`It is working and cannot take a message part-way through, so yours waits${position > 1 ? ` (number ${String(position)} in line)` : ''} and goes as its next turn when this one finishes. read_reply later.`), structuredContent: { status: 'queued', position, message_id: messageId } })
    if (typeof args.message_id === 'string') {
      // A retry: answered from what already happened, never sent twice.
      const before = givenBefore(mission, messageId)
      if (before !== undefined) return before
      const waiting = (await options.appQueue?.list().catch(() => undefined))?.filter(row => row.conversationId === id)
      const found = waiting?.findIndex(row => row.messageId === messageId) ?? -1
      if (found >= 0) return queuedMessage(found + 1)
    }
    const given = await options.steer?.(mission.missionId, { text: args.message, from, messageId }).catch(() => 'refused' as const) ?? 'refused'
    // It may still take it at its next step: queued as well, it would go twice.
    if (given === 'unconfirmed') return unconfirmedMessage(messageId)
    if (given !== 'refused') return steeredMessage(messageId)
    if (options.appQueue === undefined) return withStatus(mcpText('Still working, and its AI agent cannot take a message part-way through. read_reply until it is done, then send. Nothing was sent.', true), mission)
    let queued
    try {
      queued = await options.appQueue.add({ conversationId: id, text: args.message, messageId })
    } catch (error) {
      return mcpText(`Still working, and the message could not be queued: ${error instanceof Error ? error.message : 'the queue could not be saved'}. Nothing was sent.`, true)
    }
    if (queued.added) {
      options.noteQueued?.(mission.missionId, { text: args.message, from, messageId, position: queued.position })
      options.queueChanged?.()
    }
    // The turn may have ended while this was queued, after the run's end looked: looked at again once the claim goes.
    drainAfter.add(mission.missionId)
    return queuedMessage(queued.position)
  }
  /*
   * A TURN ENDED: what an app queued behind it goes now, one message at a time, the next ones waiting behind the turn
   * it starts. Only after a turn that COMPLETED, the window's rule (steering.ts): after a failed or stopped one they are
   * held for the person, with the reason. Run by the host on every run's end, so it never waits for a window to look.
   */
  const drain = async (endedMissionId: string): Promise<void> => {
    const queue = options.appQueue
    if (queue === undefined) return
    const rows = await queue.list().catch(() => [])
    for (const conversationId of [...new Set(rows.filter(row => row.held === undefined).map(row => row.conversationId))]) {
      if (starting.has(conversationId)) continue
      const mission = await lookup(conversationId)
      if (mission === undefined) {
        // Gone, or no longer the app's to see: held for the person.
        if ((await options.newest(conversationId).catch(() => undefined)) === endedMissionId) await queue.holdAll(conversationId, 'held — that conversation can no longer be read from here').catch(() => undefined)
        continue
      }
      // Whatever turn is now in front of it: the one it was queued behind, or one that started since.
      if (options.live(mission.missionId)) continue
      if (mission.phase !== 'completed') {
        await queue.holdAll(conversationId, `held — the turn before it ${mission.phase === 'failed' ? 'failed' : 'was stopped or did not finish'}`).catch(() => undefined)
        options.queueChanged?.()
        continue
      }
      starting.add(conversationId)
      let row
      try {
        row = await queue.take(conversationId).catch(() => undefined)
        if (row === undefined) continue
        options.queueChanged?.()
        const owner = await options.owner(mission.missionId)
        let result: McpToolResult | undefined
        try {
          result = await started({ prompt: row.text, ...(owner === undefined ? {} : { teammateId: owner }), followUpOf: mission.missionId }, conversationId, {}, mission)
        } catch {
          result = undefined
        }
        if (result === undefined) {
          // Not known whether it started: never sent again on its own.
          await queue.putBack(row, 'held — Locust could not tell whether it was sent; check the conversation before sending it again').catch(() => undefined)
        } else if (busyRefusals.has(result)) {
          // Something else started first (the window's own queue goes on run.completed): it waits for that to end.
          await queue.putBack(row).catch(() => undefined)
        } else if (result.isError === true) {
          await queue.putBack(row, `held — ${result.content.map(part => part.text).join(' ').slice(0, 300)}`).catch(() => undefined)
        }
        options.queueChanged?.()
      } finally { starting.delete(conversationId) }
    }
  }
  const call = async (name: string, arguments_: unknown): Promise<McpToolResult> => {
    const args = typeof arguments_ === 'object' && arguments_ !== null && !Array.isArray(arguments_) ? arguments_ as Record<string, unknown> : {}
    if (name === 'list_teammates') {
      const list = await options.teammates()
      if (!list.ok) return mcpText(list.error.message, true)
      const own = options.ownMode?.() === true
      const folder = options.folder?.()
      return mcpText(JSON.stringify(list.data.teammates.map(t => ({ id: t.teammateId, name: t.name, role: t.roleTitle ?? t.role, ...((t.folder ?? folder) === undefined ? {} : { folder: t.folder ?? folder }),
        runtime: t.route?.runtime ?? null, model: t.route?.model ?? null, effort: t.route?.effort ?? null, busy: options.busy(t.teammateId),
        // What a turn started from here would use, so the other app is never surprised by an edit.
        runs_in: own ? t.route?.mode ?? 'ask' : 'ask' }))))
    }
    if (name === 'list_background_runs') return mcpText(JSON.stringify(await options.background()))
    if (name === 'start_conversation') {
      /*
       * A CONVERSATION WITH NO TEAMMATE (0.879; Colin: "how you still haven't developed the ability to start
       * conversations without teammates"). The window starts one on any agent and model; an app may too, naming the
       * agent as list_models with no teammate lists them. Same Ask, same switch for mode and folder, same cards in
       * Locust's window; nothing is saved on a teammate, and send_message continues it like any ownerless conversation.
       */
      if (args.teammate === undefined) {
        if (!text(args.message, 8_000)) return mcpText('Give a message of up to 8,000 characters. Nothing was started.', true)
        if (options.models === undefined) return mcpText('This server starts a conversation only with a teammate. Name one from list_teammates. Nothing was started.', true)
        const all = (await options.models()).filter(one => one.own !== true)
        if (!text(args.runtime, 40) || !all.some(one => one.runtime === args.runtime)) {
          return mcpText(`Name a teammate, or an AI agent this Locust can run, as list_models with no teammate lists them: ${[...new Set(all.map(one => one.runtime))].join(', ') || 'none'}. Nothing was started.`, true)
        }
        return started({ prompt: args.message }, undefined, args, undefined, args.runtime as MissionRuntimeId)
      }
      if (!text(args.teammate) || !text(args.message, 8_000)) return mcpText('Choose a teammate and give it a message of up to 8,000 characters. Nothing was started.', true)
      const list = await options.teammates()
      if (!list.ok) return mcpText(list.error.message, true)
      const matches = list.data.teammates.filter(t => t.teammateId === args.teammate || t.name.toLowerCase() === (args.teammate as string).toLowerCase())
      if (matches.length !== 1) return mcpText('That teammate could not be identified. Use its id from list_teammates. Nothing was started.', true)
      return started({ prompt: args.message, teammateId: matches[0]!.teammateId }, undefined, args)
    }
    if (name === 'list_models') {
      if (options.models === undefined) return mcpText('This server does not offer a choice of model.', true)
      if (args.teammate === undefined) {
        // Every AI agent this Locust can run, for carry_on.
        const all = (await options.models()).filter(one => one.own !== true && one.older !== true)
        return mcpText(JSON.stringify([...new Set(all.map(one => one.runtime))].map(runtime => ({ runtime,
          models: all.filter(one => one.runtime === runtime).map(one => ({ id: one.id, name: one.displayName })) }))))
      }
      if (!text(args.teammate)) return mcpText('Name a teammate by its id or name from list_teammates.', true)
      const list = await options.teammates()
      if (!list.ok) return mcpText(list.error.message, true)
      const matches = list.data.teammates.filter(t => t.teammateId === args.teammate || t.name.toLowerCase() === (args.teammate as string).toLowerCase())
      if (matches.length !== 1) return mcpText('That teammate could not be identified. Use its id from list_teammates.', true)
      const route = matches[0]!.route
      if (route === undefined) return mcpText('That teammate has no AI agent set up yet. Choose one for it in Locust first.', true)
      const offered = await modelsFor(route)
      return mcpText(JSON.stringify({ teammate: matches[0]!.name, runtime: route.runtime, model: route.model, effort: route.effort ?? null,
        models: offered.filter(one => one.older !== true).map(one => ({ id: one.id, name: one.displayName, efforts: efforts(one), ...(one.defaultEffort === undefined ? {} : { default_effort: one.defaultEffort }) })) }))
    }
    if (name === 'list_routines') {
      if (options.routines === undefined) return mcpText('This Locust does not offer routines to other apps.', true)
      const [all, team] = await Promise.all([options.routines(), options.teammates()])
      const own = options.ownMode?.() === true
      const nameOf = (id: string) => (team.ok ? team.data.teammates.find(t => t.teammateId === id)?.name : undefined) ?? 'a teammate no longer here'
      return mcpText(JSON.stringify(all.map(routine => {
        const modes = stepModes(routine, team)
        const writes = modes.some(mode => !READ_ONLY.has(mode))
        const folder = (routine.inputs ?? []).some(input => input.kind === 'folder')
        return {
          id: routine.routineId, name: routine.name,
          steps: routine.steps.map((_, index) => ({ teammate: nameOf(routine.handOffs?.[index]?.teammateId ?? routine.teammateId), mode: modes[index], ...(routine.handOffs?.[index]?.check === true ? { checks_the_work: true } : {}), ...(routine.handOffs?.[index]?.askFirst === true ? { waits_for_your_ok: true } : {}) })),
          inputs: (routine.inputs ?? []).map(input => ({ key: input.key, label: input.label, kind: input.kind, required: input.required,
            ...(input.default === undefined ? {} : { default: input.default }), ...(input.choices === undefined ? {} : { choices: input.choices }) })),
          changes_files: writes,
          ...(routine.paused === true ? { paused: true } : {}),
          // Whether run_routine would start it now, and why not.
          runs_from_here: routine.paused !== true && !folder && (!writes || own),
          ...(routine.paused === true ? { why_not: 'It is paused in Locust.' } : folder ? { why_not: "It asks for a folder, which is chosen in Locust's own picker." } : writes && !own ? { why_not: "It changes files, and \"Use each teammate's own mode\" is off in Locust." } : {})
        }
      })))
    }
    if (name === 'run_routine') {
      const routine = await findRoutine(args.routine)
      if (typeof routine === 'string') return mcpText(`${routine} Nothing was started.`, true)
      if (options.runRoutine === undefined) return mcpText('This Locust does not offer routines to other apps. Nothing was started.', true)
      // Paused (0.705) is the person's word that it should not go on its own; another app's request is not theirs.
      if (routine.paused === true) return mcpText(`"${routine.name}" is paused in Locust. Resume it there, or run it from Locust. Nothing was started.`, true)
      if ((routine.inputs ?? []).some(input => input.kind === 'folder')) {
        return mcpText(`"${routine.name}" asks for a folder, which is chosen in Locust's own picker. Run it from Locust. Nothing was started.`, true)
      }
      const team = await options.teammates()
      const modes = stepModes(routine, team)
      const writing = modes.findIndex(mode => !READ_ONLY.has(mode))
      if (writing >= 0 && options.ownMode?.() !== true) {
        return mcpText(`"${routine.name}" changes files (step ${String(writing + 1)} runs in ${MODE_NAME[modes[writing]!]}). Turn on "Use each teammate's own mode" in Locust's Settings to let other apps run it. Nothing was started.`, true)
      }
      // Strings only; the runner's own reader checks each against the routine's inputs.
      let values: Record<string, string> | undefined
      if (args.values !== undefined) {
        if (typeof args.values !== 'object' || args.values === null || Array.isArray(args.values)) return mcpText('values must be an object of input keys to text. Nothing was started.', true)
        const entries = Object.entries(args.values as Record<string, unknown>)
        if (entries.length > 12 || entries.some(([key, value]) => !text(key, 80) || typeof value !== 'string' || value.length > 4_000)) return mcpText('values must be at most 12 input keys, each to text of up to 4,000 characters. Nothing was started.', true)
        values = Object.fromEntries(entries) as Record<string, string>
      }
      const result = await options.runRoutine(routine.routineId, values)
      if (!result.ok) return mcpText(result.error.message, true)
      routinesStartedHere.add(routine.routineId)
      return mcpText(JSON.stringify({ routine_id: routine.routineId, steps: routine.steps.length, first_conversation_id: result.data.missionId }))
    }
    if (name === 'routine_status') {
      const routine = await findRoutine(args.routine)
      if (typeof routine === 'string') return mcpText(routine, true)
      if (!routinesStartedHere.has(routine.routineId)) return mcpText('This server has not started that routine since Locust opened. Its runs are in Locust.', true)
      const step = options.routineSteps?.().find(entry => entry.routineId === routine.routineId)
      if (step !== undefined) {
        // This app cannot answer a card: there is no tool for it, by design.
        if (options.waiting?.(step.missionId) === true) return mcpText(`Waiting for the person to approve or deny an action in Locust's window (step ${String(step.step)} of ${String(step.of)}). This app cannot answer it; routine_status again later.`)
        return mcpText(`Still working: step ${String(step.step)} of ${String(step.of)}.`)
      }
      const execution = routine.execution
      if (execution !== undefined && execution.status === 'held') {
        return mcpText(`Stopped at step ${String(execution.step)} of ${String(execution.of)} and waiting for the person in Locust${execution.reason === undefined ? '.' : `: ${execution.reason}`}`, true)
      }
      if (execution !== undefined && execution.status !== 'abandoned') return mcpText(`Still working: step ${String(execution.step)} of ${String(execution.of)}.`)
      if (routine.lastFailed !== undefined) return mcpText(`The run ended with its check still failing: ${routine.lastFailed}`, true)
      const last = options.routineLastStep?.(routine.routineId)
      if (last === undefined) return mcpText('The run ended, and Locust has no answer from it to give.', true)
      const read = await options.read(await options.newest(last))
      if (!read.ok) return mcpText('The run ended, but its last answer could not be read from the local ledger.', true)
      const answer = answerOf(read.data.mission)
      if (answer.isError === true || routine.staged === undefined) return answer
      return mcpText(`Its changes are waiting in Locust under Routines for the person to Keep or Discard; nothing has reached the folder yet.\n\n${answer.content[0]!.text}`)
    }
    if (name === 'list_conversations' && options.conversations !== undefined) {
      if (options.seeAll?.() !== true) return mcpText('Off: this app sees only the conversations it started. The person can turn on "Let apps see your conversations" in Locust\'s Settings.')
      const list = await options.teammates()
      const names = new Map(list.ok ? list.data.teammates.map(t => [t.teammateId, t.name] as const) : [])
      const rows = []
      for (const turn of await options.conversations()) {
        const owner = await options.owner(turn.missionId)
        const stopped = options.live(turn.missionId) ? undefined : stoppedReason(turn)
        rows.push({ conversation_id: turn.missionId, teammate: owner === undefined ? null : names.get(owner) ?? null,
          title: (list.ok ? list.data.missionTitles[turn.missionId] : undefined) ?? turn.prompt.slice(0, 80),
          started_by: turn.startedBy?.kind === 'mcp' ? 'an app' : 'the person', runtime: turn.runtime, model: turn.model,
          state: options.live(turn.missionId) ? (options.waiting?.(turn.missionId) === true ? 'waiting for the person in Locust' : 'working')
            : stopped === 'plan' ? 'stopped: its plan ran out' : stopped === 'provider' ? 'stopped: its provider failed' : stopped === 'process' ? 'stopped: its process failed' : stopped === 'cut-off' ? 'stopped: Locust closed while it was working' : turn.phase,
          folder: await options.turnFolder?.(turn.missionId) ?? conversationFolder(turn.startedBy) ?? null,
          ...(stopped === undefined ? {} : { can_carry_on: true }), updated: turn.lastUpdatedAt })
      }
      return mcpText(JSON.stringify(rows))
    }
    if (name === 'read_usage' && options.usage !== undefined) {
      const read = await options.usage().catch(() => undefined)
      if (read === undefined) return mcpText('Locust could not read its usage records just now. Try again shortly.', true)
      return mcpText(JSON.stringify({ usage: read.windows, at_limit: read.atLimit }))
    }
    if (name === 'set_teammate_model' && options.saveModel !== undefined) {
      if (options.seeAll?.() !== true || options.ownMode?.() !== true) return mcpText('Off: an app sets a teammate\'s model only while the person has turned on both "Let apps see your conversations" and "Use each teammate\'s own mode" in Locust\'s Settings. Nothing was changed.', true)
      if (!text(args.teammate) || !text(args.model) || (args.effort !== undefined && !text(args.effort, 40))) return mcpText('Give a teammate by name or id and a model from list_models, and optionally an effort. Nothing was changed.', true)
      const list = await options.teammates()
      if (!list.ok) return mcpText(list.error.message, true)
      const wanted = (args.teammate as string).trim().toLowerCase()
      const teammate = list.data.teammates.find(t => t.teammateId === args.teammate || t.name.toLowerCase() === wanted)
      if (teammate === undefined) return mcpText('No teammate has that name or id. Nothing was changed.', true)
      if (teammate.route === undefined) return mcpText(`${teammate.name} has no AI agent set up yet. Choose one in Locust first. Nothing was changed.`, true)
      const offered = await modelsFor(teammate.route)
      const asked = (args.model as string).trim().toLowerCase()
      const model = offered.find(one => one.id.toLowerCase() === asked || one.displayName.toLowerCase() === asked)
      if (model === undefined) return mcpText(`That model is not one ${teammate.route.runtime} offers in this Locust. Ask list_models for ${teammate.name}'s choices. Nothing was changed.`, true)
      const effort = typeof args.effort === 'string' ? args.effort.trim().toLowerCase() : undefined
      if (effort !== undefined && !efforts(model).includes(effort)) return mcpText(efforts(model).length === 0 ? `${model.displayName} takes no effort level here: leave effort out. Nothing was changed.` : `${model.displayName} takes these efforts here: ${efforts(model).join(', ')}. Nothing was changed.`, true)
      // Its agent, account and mode stay; the saved effort stays when the new model takes it.
      const kept = effort ?? (teammate.route.effort !== undefined && efforts(model).includes(teammate.route.effort) ? teammate.route.effort : undefined)
      const { effort: _was, ...rest } = teammate.route
      const route: TeammateRoute = { ...rest, model: model.id, ...(kept === undefined ? {} : { effort: kept }) }
      const refused = await options.saveModel(teammate.teammateId, route)
      if (refused !== undefined) return mcpText(`${refused} Nothing was changed.`, true)
      return mcpText(JSON.stringify({ teammate: teammate.name, runtime: route.runtime, model: route.model, ...(kept === undefined ? {} : { effort: kept }) }))
    }
    if (name === 'carry_on' && options.carryOn !== undefined) {
      if (!text(args.conversation_id)) return mcpText('Give a conversation id from start_conversation or list_conversations.', true)
      const mission = await lookup(args.conversation_id)
      if (mission === undefined) return mcpText('That conversation could not be read from the local ledger. Use an id returned by this server.', true)
      if (options.live(mission.missionId)) return mcpText('It is still working, so there is nothing to carry on. Nothing was started.', true)
      // The stopped turn's own mode, as its card carries it on -- but never above what an app's turns may run in.
      const mode = mission.mode ?? (mission.sandbox === 'read-only' ? 'ask' : 'accept-edits')
      if (mode !== 'ask' && options.ownMode?.() !== true) return mcpText(`That turn ran in ${mode}, not Ask. An app carries on only an Ask turn unless the person has turned on "Use each teammate's own mode" in Locust; they can carry it on from its card there. Nothing was started.`, true)
      const all = options.models === undefined ? [] : (await options.models()).filter(one => one.own !== true)
      const offered = all.filter(one => one.runtime === args.runtime)
      if (!text(args.runtime, 40) || offered.length === 0) return mcpText(`Name an AI agent this Locust can run, as list_models with no teammate lists them: ${[...new Set(all.map(one => one.runtime))].join(', ') || 'none'}. Nothing was started.`, true)
      const asked = text(args.model) ? offered.find(one => one.id === args.model || one.displayName.toLowerCase() === (args.model as string).toLowerCase()) : undefined
      if (text(args.model) && asked === undefined) return mcpText(`${args.runtime} does not offer that model here. Use one from list_models. Nothing was started.`, true)
      if (args.message !== undefined && !text(args.message, 8_000)) return mcpText('message is up to 8,000 characters. Nothing was started.', true)
      const message = typeof args.message === 'string' ? args.message : undefined
      const stopped = stoppedReason(mission)
      const route = { runtime: args.runtime as MissionRuntimeId, ...(asked === undefined ? {} : { model: asked.id }) }
      // The card's own press when nothing is added to it.
      const also = { ...(stopped === 'cut-off' ? { cutOff: true } : {}), ...(message === undefined ? {} : { message }) }
      const carried = await (Object.keys(also).length === 0 ? options.carryOn(mission.missionId, route) : options.carryOn(mission.missionId, route, also))
      if (!carried.ok) return mcpText(`${carried.message} Nothing was started.`, true)
      const folder = await options.turnFolder?.(carried.missionId) ?? carried.folder
      return mcpText(JSON.stringify({ conversation_id: carried.missionId, runtime: args.runtime, ...(asked === undefined ? {} : { model: asked.id }), mode, ...(folder === undefined ? {} : { folder }) }))
    }
    if (name === 'stop_turn' && options.cancel !== undefined) {
      if (!text(args.conversation_id)) return mcpText('Give a conversation id returned by start_conversation.', true)
      const mission = await lookup(args.conversation_id)
      if (mission === undefined) return mcpText('That conversation could not be read from the local ledger. Use an id returned by this server.', true)
      // Only a turn an app started: the person may have gone on in Locust's window, and that turn is theirs to stop.
      if (mission.startedBy?.kind !== 'mcp' && options.seeAll?.() !== true) return mcpText('The newest turn there was started by the person in Locust. Only they can stop it. Nothing was stopped.', true)
      if (!options.live(mission.missionId)) return mcpText('Nothing is running in that conversation now. Nothing was stopped.')
      return options.cancel(mission.runId)
        ? mcpText('Stopping it. What it already changed stays; the person can undo that turn in Locust.')
        : mcpText('Locust could not stop it from here. The person can stop it in Locust.', true)
    }
    if (name === 'answer_question') {
      if (!text(args.conversation_id)) return mcpText('Give a conversation id from start_conversation or list_conversations.', true)
      const id = args.conversation_id
      if (starting.has(id)) return mcpText('Still working: starting the next turn. Nothing was sent.', true)
      starting.add(id)
      try {
        const mission = await lookup(id)
        if (mission === undefined) return mcpText('That conversation could not be read from the local ledger. Use an id returned by this server.', true)
        if (options.live(mission.missionId)) return mcpText('It is still working, so there is no question to answer yet. read_reply first. Nothing was sent.', true)
        const asked = questionOf(mission)
        if (asked === undefined) return mcpText('Its newest answer asks no question with choices. Use send_message to reply in words. Nothing was sent.', true)
        const given = args.choice
        const option = typeof given === 'number' && Number.isInteger(given)
          ? asked.options[given - 1]
          : typeof given === 'string' ? asked.options.find(one => one.label.toLowerCase() === given.trim().toLowerCase()) : undefined
        if (option === undefined) return mcpText(`Choose one of: ${asked.options.map((one, index) => `${index + 1} ${one.label}`).join('; ')}. Nothing was sent.`, true)
        const owner = await options.owner(mission.missionId)
        // The words a press on the card sends (decisionReply), as the next turn: the thread shows it as the answer given.
        return await started({ prompt: decisionReply(option), ...(owner === undefined ? {} : { teammateId: owner }), followUpOf: mission.missionId }, id, {}, mission)
      } finally { starting.delete(id) }
    }
    if (name === 'send_message' || name === 'read_reply') {
      if (!text(args.conversation_id)) return mcpText('Give a conversation id returned by start_conversation.', true)
      const id = args.conversation_id
      if (starting.has(id)) return { ...mcpText('Still working: starting the next turn.'), structuredContent: { status: 'working', runtime: null, model: null, folder: null, can_carry_on: false } }
      // Claim before the first read: concurrent sends must not both resume
      // the same old tip, even if the first finishes while the second reads.
      if (name === 'send_message') starting.add(id)
      try {
        let mission = await lookup(id)
        if (mission === undefined) return mcpText('That conversation could not be read from the local ledger. Use an id returned by this server.', true)
        // WAITING FOR THE ANSWER (0.842): an app asks read_reply again and again while a turn works -- on Claude on the
        // web every call is one more Allow -- so it may wait here for the turn to end or a card to come up, up to
        // MCP_WAIT_LIMIT_S: under the relay's 30 seconds and the bridge's 60.
        if (name === 'read_reply' && typeof args.wait_seconds === 'number' && Number.isFinite(args.wait_seconds)) {
          const looking = mission.missionId
          for (let left = Math.min(Math.max(Math.floor(args.wait_seconds), 0), MCP_WAIT_LIMIT_S) * 2; left > 0 && options.live(looking) && options.waiting?.(looking) !== true; left--) await pause(500)
          mission = await lookup(id)
          if (mission === undefined) return mcpText('That conversation could not be read from the local ledger. Use an id returned by this server.', true)
        }
        // A server with neither (a voice call's) says it is still working, as before.
        if (name === 'send_message' && options.live(mission.missionId) && (options.steer !== undefined || options.appQueue !== undefined)) return await whileWorking(id, mission, args)
        if (options.live(mission.missionId)) {
          // This app cannot answer a card: there is no tool for it, by design.
          if (options.waiting?.(mission.missionId) === true) return withStatus(mcpText("Waiting for the person to approve or deny an action in Locust's window. This app cannot answer it; read_reply again later."), mission)
          const last = mission.events.findLast(e => e.type === 'tool.started' || e.type === 'step.started')
          const doing = last?.type === 'tool.started' ? last.payload.title ?? `Using ${last.payload.name}` : last?.type === 'step.started' ? last.payload.message : undefined
          return withStatus(mcpText(`Still working${doing ? `: ${doing}` : ': waiting for the AI agent to answer.'}`), mission)
        }
        if (name === 'send_message') {
          if (!text(args.message, 8_000)) return mcpText('Give a message of up to 8,000 characters. Nothing was sent.', true)
          // A retry of a message the turn was handed before it ended -- an app that stopped waiting for the first
          // answer, say -- is answered from that turn's record, never started as a new turn (review 13 Dec 2026, E1).
          const before = text(args.message_id, 200) ? givenBefore(mission, args.message_id.trim()) : undefined
          if (before !== undefined) return before
          const owner = await options.owner(mission.missionId)
          // Keep the claim until startup settles, including the saved-mode lookup. No teammate: the conversation's own.
          return await started({ prompt: args.message, ...(owner === undefined ? {} : { teammateId: owner }), followUpOf: mission.missionId }, id, args, mission)
        }
        return withStatus(answerOf(mission), mission)
      } finally {
        if (name === 'send_message') {
          starting.delete(id)
          for (const behind of [...drainAfter]) {
            drainAfter.delete(behind)
            if (!options.live(behind)) void drain(behind).catch(() => undefined)
          }
        }
      }
    }
    return mcpText('That tool is not offered by Locust.', true)
  }
  return Object.assign(call, { drain })
}
