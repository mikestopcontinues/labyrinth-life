/**
 * SQLite storage layer for `GameRoom` Durable Objects: owns schema DDL, atomic room/seat/action
 * writes, credential hash queries, and row-to-snapshot conversion.
 */
import { parseTrustedJson } from './http.js';
import { verifyTokenHash } from './roomAuth.js';
import { verifyRoomAccessCredentials, type RoomActionRowLike } from './roomLifecycle.js';

type JsonLeaf = string | number | boolean | null;
type JsonNested = JsonLeaf | JsonLeaf[] | { [key: string]: JsonLeaf | JsonLeaf[] };
type JsonEntry = JsonNested | JsonNested[] | { [key: string]: JsonNested };
type RoomRulesetJson = { [key: string]: JsonEntry };

export interface RoomSeat {
  seatIndex: number;
  playerName: string;
  connected: boolean;
}

export interface RoomSnapshot {
  roomId: string;
  seed: string;
  maxPlayers: number;
  targetPoints: number;
  ruleset: RoomRulesetJson;
  seats: RoomSeat[];
  actionSeq: number;
}

export interface RoomMetaRow {
  [key: string]: SqlStorageValue;
  room_id: string;
  seed: string;
  max_players: number;
  target_points: number;
  ruleset_json: string;
  seats_json: string;
  action_seq: number;
  invite_token_sha256: ArrayBuffer;
  last_active_ms: number;
}

export interface RoomActionRow extends RoomActionRowLike {
  [key: string]: SqlStorageValue;
  seq: number;
  seat_index: number;
  action_json: string;
}

type SeatTokenRow = {
  token_sha256: ArrayBuffer;
};

type SeatExistsRow = {
  seat_index: number;
};

type ActionJsonRow = {
  action_json: string;
};

export type RoomMutation =
  | {
      readonly kind: 'seats-updated';
      readonly seatsJson: string;
      readonly snapshot: RoomSnapshot;
    }
  | {
      readonly kind: 'action-appended';
      readonly action: {
        readonly seq: number;
        readonly seatIndex: number;
        readonly actionJson: string;
      };
      readonly snapshot: RoomSnapshot;
    };

export class RoomStore {
  private schemaReady = false;

  constructor(private readonly storage: DurableObjectStorage) {}

  ensureSchema(): void {
    if (this.schemaReady) return;
    this.storage.sql.exec(`
      CREATE TABLE IF NOT EXISTS room_meta (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        room_id TEXT NOT NULL,
        seed TEXT NOT NULL,
        max_players INTEGER NOT NULL,
        target_points INTEGER NOT NULL,
        ruleset_json TEXT NOT NULL,
        seats_json TEXT NOT NULL,
        action_seq INTEGER NOT NULL,
        invite_token_sha256 BLOB NOT NULL,
        last_active_ms INTEGER NOT NULL
      )
    `);
    this.storage.sql.exec(`
      CREATE TABLE IF NOT EXISTS room_actions (
        seq INTEGER PRIMARY KEY,
        seat_index INTEGER NOT NULL,
        action_json TEXT NOT NULL
      )
    `);
    this.storage.sql.exec(`
      CREATE TABLE IF NOT EXISTS room_seat_tokens (
        seat_index INTEGER PRIMARY KEY,
        token_sha256 BLOB NOT NULL,
        role TEXT NOT NULL CHECK (role IN ('human', 'bot')),
        created_at TEXT NOT NULL
      )
    `);
    this.schemaReady = true;
  }

  resetSchemaFlag(): void {
    this.schemaReady = false;
  }

  loadMeta(): RoomMetaRow | null {
    this.ensureSchema();
    const rows = this.storage.sql
      .exec<RoomMetaRow>(
        'SELECT room_id, seed, max_players, target_points, ruleset_json, seats_json, action_seq, invite_token_sha256, last_active_ms FROM room_meta WHERE id = 1',
      )
      .toArray();
    return rows[0] ?? null;
  }

  snapshotFromMeta(meta: RoomMetaRow): RoomSnapshot {
    return {
      roomId: meta.room_id,
      seed: meta.seed,
      maxPlayers: meta.max_players,
      targetPoints: meta.target_points,
      ruleset: parseTrustedJson<RoomRulesetJson>(meta.ruleset_json),
      seats: parseTrustedJson<RoomSeat[]>(meta.seats_json),
      actionSeq: meta.action_seq,
    };
  }

  insertRoomInit(params: {
    readonly snapshot: RoomSnapshot;
    readonly canonicalRulesetJson: string;
    readonly seatsJson: string;
    readonly inviteBlob: ArrayBuffer;
    readonly nowMs: number;
    readonly hostSeat?: {
      readonly seatIndex: number;
      readonly tokenBlob: ArrayBuffer;
      readonly createdAt: string;
    };
  }): void {
    this.ensureSchema();
    this.storage.transactionSync(() => {
      this.storage.sql.exec(
        `INSERT INTO room_meta (
          id, room_id, seed, max_players, target_points, ruleset_json, seats_json, action_seq, invite_token_sha256, last_active_ms
        ) VALUES (1, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
        params.snapshot.roomId,
        params.snapshot.seed,
        params.snapshot.maxPlayers,
        params.snapshot.targetPoints,
        params.canonicalRulesetJson,
        params.seatsJson,
        0,
        params.inviteBlob,
        params.nowMs,
      );
      if (params.hostSeat !== undefined) {
        this.storage.sql.exec(
          "INSERT INTO room_seat_tokens (seat_index, token_sha256, role, created_at) VALUES (?, ?, 'human', ?)",
          params.hostSeat.seatIndex,
          params.hostSeat.tokenBlob,
          params.hostSeat.createdAt,
        );
      }
    });
  }

  touchActivity(nowMs: number): void {
    this.ensureSchema();
    this.storage.sql.exec('UPDATE room_meta SET last_active_ms = ? WHERE id = 1', nowMs);
  }

  updateSeats(seatsJson: string, nowMs: number): void {
    this.ensureSchema();
    this.storage.sql.exec(
      'UPDATE room_meta SET seats_json = ?, last_active_ms = ? WHERE id = 1',
      seatsJson,
      nowMs,
    );
  }

  commitJoinSeat(
    seatsJson: string,
    seatIndex: number,
    tokenBlob: ArrayBuffer,
    createdAt: string,
    nowMs: number,
  ): void {
    this.ensureSchema();
    this.storage.transactionSync(() => {
      this.storage.sql.exec(
        'UPDATE room_meta SET seats_json = ?, last_active_ms = ? WHERE id = 1',
        seatsJson,
        nowMs,
      );
      this.storage.sql.exec(
        "INSERT INTO room_seat_tokens (seat_index, token_sha256, role, created_at) VALUES (?, ?, 'human', ?)",
        seatIndex,
        tokenBlob,
        createdAt,
      );
    });
  }

  commitAction(seq: number, seatIndex: number, actionJson: string, nowMs: number): void {
    this.ensureSchema();
    this.storage.transactionSync(() => {
      this.storage.sql.exec(
        'INSERT INTO room_actions (seq, seat_index, action_json) VALUES (?, ?, ?)',
        seq,
        seatIndex,
        actionJson,
      );
      this.storage.sql.exec(
        'UPDATE room_meta SET action_seq = ?, last_active_ms = ? WHERE id = 1',
        seq,
        nowMs,
      );
    });
  }

  loadAllActionJson(): string[] {
    this.ensureSchema();
    return this.storage.sql
      .exec<ActionJsonRow>('SELECT action_json FROM room_actions ORDER BY seq ASC')
      .toArray()
      .map((row) => row.action_json);
  }

  listActions(afterSeq: number, limitPlusOne: number): RoomActionRow[] {
    this.ensureSchema();
    return this.storage.sql
      .exec<RoomActionRow>(
        'SELECT seq, seat_index, action_json FROM room_actions WHERE seq > ? ORDER BY seq ASC LIMIT ?',
        afterSeq,
        limitPlusOne,
      )
      .toArray();
  }

  verifyInviteTokenHash(providedHash: Uint8Array): boolean {
    const meta = this.loadMeta();
    return verifyTokenHash(providedHash, meta?.invite_token_sha256 ?? null);
  }

  verifySeatTokenHash(seatIndex: number, providedHash: Uint8Array): boolean {
    this.ensureSchema();
    const rows = this.storage.sql
      .exec<SeatTokenRow>(
        'SELECT token_sha256 FROM room_seat_tokens WHERE seat_index = ?',
        seatIndex,
      )
      .toArray();
    return verifyTokenHash(providedHash, rows[0]?.token_sha256 ?? null);
  }

  verifyRoomReadHash(meta: RoomMetaRow, providedHash: Uint8Array): boolean {
    this.ensureSchema();
    const seatRows = this.storage.sql
      .exec<SeatTokenRow>('SELECT token_sha256 FROM room_seat_tokens')
      .toArray();
    return verifyRoomAccessCredentials(
      providedHash,
      meta.invite_token_sha256,
      seatRows.map((row) => row.token_sha256),
    );
  }

  hasSeatToken(seatIndex: number): boolean {
    this.ensureSchema();
    const rows = this.storage.sql
      .exec<SeatExistsRow>(
        'SELECT seat_index FROM room_seat_tokens WHERE seat_index = ?',
        seatIndex,
      )
      .toArray();
    return rows.length > 0;
  }
}
