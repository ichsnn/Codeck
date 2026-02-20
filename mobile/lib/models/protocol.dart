/// Protocol models mirroring crates/codeck-core/src/protocol.rs
///
/// Rust uses `#[serde(tag = "type", content = "payload")]` which produces:
///   - Struct payloads:  {"type": "SendPrompt", "payload": {...}}
///   - Inline payloads:  {"type": "Ping", "payload": {"timestamp": 123}}
///   - Unit variants:    {"type": "ListProjects"}  (no payload key)
///   - Vec payloads:     {"type": "FileChanges", "payload": [...]}
library;

// ── Enums ──────────────────────────────────────────────────────

enum ChunkType {
  stdout,
  stderr,
  thinking,
  code,
  system;

  String toJson() => switch (this) {
        stdout => 'Stdout',
        stderr => 'Stderr',
        thinking => 'Thinking',
        code => 'Code',
        system => 'System',
      };

  static ChunkType fromJson(String s) => switch (s) {
        'Stdout' => stdout,
        'Stderr' => stderr,
        'Thinking' => thinking,
        'Code' => code,
        'System' => system,
        _ => throw FormatException('Unknown ChunkType: $s'),
      };
}

enum RiskLevel {
  low,
  medium,
  high,
  critical;

  String toJson() => switch (this) {
        low => 'Low',
        medium => 'Medium',
        high => 'High',
        critical => 'Critical',
      };

  static RiskLevel fromJson(String s) => switch (s) {
        'Low' => low,
        'Medium' => medium,
        'High' => high,
        'Critical' => critical,
        _ => throw FormatException('Unknown RiskLevel: $s'),
      };
}

enum ChangeType {
  created,
  modified,
  deleted,
  renamed;

  /// Rust serde produces:
  ///   "Created", "Modified", "Deleted", {"Renamed": {"from": "..."}}
  static (ChangeType, String?) fromJson(Object json) {
    if (json is String) {
      return switch (json) {
        'Created' => (created, null),
        'Modified' => (modified, null),
        'Deleted' => (deleted, null),
        _ => throw FormatException('Unknown ChangeType: $json'),
      };
    }
    if (json is Map<String, dynamic> && json.containsKey('Renamed')) {
      final inner = json['Renamed'] as Map<String, dynamic>;
      return (renamed, inner['from'] as String?);
    }
    throw FormatException('Unknown ChangeType: $json');
  }

  Object toJson({String? renamedFrom}) => switch (this) {
        created => 'Created',
        modified => 'Modified',
        deleted => 'Deleted',
        renamed => {
          'Renamed': {'from': renamedFrom ?? ''}
        },
      };
}

// ── Payload classes ────────────────────────────────────────────

class PromptRequest {
  final String id;
  final String prompt;
  final String? projectPath;
  final List<String> contextFiles;
  final bool autoApprove;

  const PromptRequest({
    required this.id,
    required this.prompt,
    this.projectPath,
    this.contextFiles = const [],
    this.autoApprove = false,
  });

  Map<String, dynamic> toJson() => {
        'id': id,
        'prompt': prompt,
        if (projectPath != null) 'project_path': projectPath,
        'context_files': contextFiles,
        'auto_approve': autoApprove,
      };

  factory PromptRequest.fromJson(Map<String, dynamic> j) => PromptRequest(
        id: j['id'] as String,
        prompt: j['prompt'] as String,
        projectPath: j['project_path'] as String?,
        contextFiles: (j['context_files'] as List<dynamic>?)
                ?.map((e) => e as String)
                .toList() ??
            const [],
        autoApprove: j['auto_approve'] as bool? ?? false,
      );
}

class OutputChunk {
  final String sessionId;
  final String content;
  final ChunkType chunkType;
  final String timestamp;

  const OutputChunk({
    required this.sessionId,
    required this.content,
    required this.chunkType,
    required this.timestamp,
  });

  factory OutputChunk.fromJson(Map<String, dynamic> j) => OutputChunk(
        sessionId: j['session_id'] as String,
        content: j['content'] as String,
        chunkType: ChunkType.fromJson(j['chunk_type'] as String),
        timestamp: j['timestamp'] as String,
      );

  Map<String, dynamic> toJson() => {
        'session_id': sessionId,
        'content': content,
        'chunk_type': chunkType.toJson(),
        'timestamp': timestamp,
      };
}

class PermissionRequest {
  final String id;
  final String sessionId;
  final String action;
  final String detail;
  final RiskLevel riskLevel;
  final String timestamp;

  const PermissionRequest({
    required this.id,
    required this.sessionId,
    required this.action,
    required this.detail,
    required this.riskLevel,
    required this.timestamp,
  });

  factory PermissionRequest.fromJson(Map<String, dynamic> j) =>
      PermissionRequest(
        id: j['id'] as String,
        sessionId: j['session_id'] as String,
        action: j['action'] as String,
        detail: j['detail'] as String,
        riskLevel: RiskLevel.fromJson(j['risk_level'] as String),
        timestamp: j['timestamp'] as String,
      );

  Map<String, dynamic> toJson() => {
        'id': id,
        'session_id': sessionId,
        'action': action,
        'detail': detail,
        'risk_level': riskLevel.toJson(),
        'timestamp': timestamp,
      };
}

class PermissionResponse {
  final String requestId;
  final bool approved;

  const PermissionResponse({required this.requestId, required this.approved});

  Map<String, dynamic> toJson() => {
        'request_id': requestId,
        'approved': approved,
      };

  factory PermissionResponse.fromJson(Map<String, dynamic> j) =>
      PermissionResponse(
        requestId: j['request_id'] as String,
        approved: j['approved'] as bool,
      );
}

class FileChange {
  final String path;
  final ChangeType changeType;
  final String? renamedFrom;
  final String? diff;
  final int linesAdded;
  final int linesRemoved;

  const FileChange({
    required this.path,
    required this.changeType,
    this.renamedFrom,
    this.diff,
    this.linesAdded = 0,
    this.linesRemoved = 0,
  });

  factory FileChange.fromJson(Map<String, dynamic> j) {
    final (ct, from) = ChangeType.fromJson(j['change_type']);
    return FileChange(
      path: j['path'] as String,
      changeType: ct,
      renamedFrom: from,
      diff: j['diff'] as String?,
      linesAdded: j['lines_added'] as int? ?? 0,
      linesRemoved: j['lines_removed'] as int? ?? 0,
    );
  }

  Map<String, dynamic> toJson() => {
        'path': path,
        'change_type': changeType.toJson(renamedFrom: renamedFrom),
        if (diff != null) 'diff': diff,
        'lines_added': linesAdded,
        'lines_removed': linesRemoved,
      };
}

class ExecutionSummary {
  final String sessionId;
  final String prompt;
  final List<FileChange> filesChanged;
  final int durationMs;
  final bool success;
  final String summary;

  const ExecutionSummary({
    required this.sessionId,
    required this.prompt,
    required this.filesChanged,
    required this.durationMs,
    required this.success,
    required this.summary,
  });

  factory ExecutionSummary.fromJson(Map<String, dynamic> j) =>
      ExecutionSummary(
        sessionId: j['session_id'] as String,
        prompt: j['prompt'] as String,
        filesChanged: (j['files_changed'] as List<dynamic>)
            .map((e) => FileChange.fromJson(e as Map<String, dynamic>))
            .toList(),
        durationMs: j['duration_ms'] as int,
        success: j['success'] as bool,
        summary: j['summary'] as String,
      );

  Map<String, dynamic> toJson() => {
        'session_id': sessionId,
        'prompt': prompt,
        'files_changed': filesChanged.map((e) => e.toJson()).toList(),
        'duration_ms': durationMs,
        'success': success,
        'summary': summary,
      };
}

class ProjectInfo {
  final String path;
  final String name;
  final String? lastUsed;
  final String? gitBranch;

  const ProjectInfo({
    required this.path,
    required this.name,
    this.lastUsed,
    this.gitBranch,
  });

  factory ProjectInfo.fromJson(Map<String, dynamic> j) => ProjectInfo(
        path: j['path'] as String,
        name: j['name'] as String,
        lastUsed: j['last_used'] as String?,
        gitBranch: j['git_branch'] as String?,
      );

  Map<String, dynamic> toJson() => {
        'path': path,
        'name': name,
        if (lastUsed != null) 'last_used': lastUsed,
        if (gitBranch != null) 'git_branch': gitBranch,
      };
}

class SessionRecord {
  final String id;
  final String prompt;
  final String timestamp;
  final int filesChanged;
  final bool success;

  const SessionRecord({
    required this.id,
    required this.prompt,
    required this.timestamp,
    required this.filesChanged,
    required this.success,
  });

  factory SessionRecord.fromJson(Map<String, dynamic> j) => SessionRecord(
        id: j['id'] as String,
        prompt: j['prompt'] as String,
        timestamp: j['timestamp'] as String,
        filesChanged: j['files_changed'] as int,
        success: j['success'] as bool,
      );

  Map<String, dynamic> toJson() => {
        'id': id,
        'prompt': prompt,
        'timestamp': timestamp,
        'files_changed': filesChanged,
        'success': success,
      };
}

class DaemonStatus {
  final String version;
  final int uptimeSecs;
  final String? activeProject;
  final bool claudeCodeRunning;
  final int connectedDevices;

  const DaemonStatus({
    required this.version,
    required this.uptimeSecs,
    this.activeProject,
    required this.claudeCodeRunning,
    required this.connectedDevices,
  });

  factory DaemonStatus.fromJson(Map<String, dynamic> j) => DaemonStatus(
        version: j['version'] as String,
        uptimeSecs: j['uptime_secs'] as int,
        activeProject: j['active_project'] as String?,
        claudeCodeRunning: j['claude_code_running'] as bool,
        connectedDevices: j['connected_devices'] as int,
      );

  Map<String, dynamic> toJson() => {
        'version': version,
        'uptime_secs': uptimeSecs,
        if (activeProject != null) 'active_project': activeProject,
        'claude_code_running': claudeCodeRunning,
        'connected_devices': connectedDevices,
      };
}

// ── ClientMessage (Mobile → Daemon) ────────────────────────────

sealed class ClientMessage {
  const ClientMessage();

  Map<String, dynamic> toJson();
}

class SendPromptMsg extends ClientMessage {
  final PromptRequest request;
  const SendPromptMsg(this.request);

  @override
  Map<String, dynamic> toJson() => {
        'type': 'SendPrompt',
        'payload': request.toJson(),
      };
}

class PermissionResponseMsg extends ClientMessage {
  final PermissionResponse response;
  const PermissionResponseMsg(this.response);

  @override
  Map<String, dynamic> toJson() => {
        'type': 'PermissionResponse',
        'payload': response.toJson(),
      };
}

class ListProjectsMsg extends ClientMessage {
  const ListProjectsMsg();

  @override
  Map<String, dynamic> toJson() => {'type': 'ListProjects'};
}

class SwitchProjectMsg extends ClientMessage {
  final String path;
  const SwitchProjectMsg(this.path);

  @override
  Map<String, dynamic> toJson() => {
        'type': 'SwitchProject',
        'payload': {'path': path},
      };
}

class GetHistoryMsg extends ClientMessage {
  final int limit;
  const GetHistoryMsg({this.limit = 50});

  @override
  Map<String, dynamic> toJson() => {
        'type': 'GetHistory',
        'payload': {'limit': limit},
      };
}

class CancelExecutionMsg extends ClientMessage {
  const CancelExecutionMsg();

  @override
  Map<String, dynamic> toJson() => {'type': 'CancelExecution'};
}

class PingMsg extends ClientMessage {
  final int timestamp;
  const PingMsg(this.timestamp);

  @override
  Map<String, dynamic> toJson() => {
        'type': 'Ping',
        'payload': {'timestamp': timestamp},
      };
}

class PairRequestMsg extends ClientMessage {
  final String code;
  final String deviceName;
  const PairRequestMsg({required this.code, required this.deviceName});

  @override
  Map<String, dynamic> toJson() => {
        'type': 'PairRequest',
        'payload': {'code': code, 'device_name': deviceName},
      };
}

class AuthenticateMsg extends ClientMessage {
  final String token;
  const AuthenticateMsg(this.token);

  @override
  Map<String, dynamic> toJson() => {
        'type': 'Authenticate',
        'payload': {'token': token},
      };
}

// ── ServerMessage (Daemon → Mobile) ────────────────────────────

sealed class ServerMessage {
  const ServerMessage();

  factory ServerMessage.fromJson(Map<String, dynamic> json) {
    final type = json['type'] as String;
    final payload = json['payload'];

    return switch (type) {
      'OutputChunk' => OutputChunkMsg(
          OutputChunk.fromJson(payload as Map<String, dynamic>)),
      'PermissionRequest' => PermissionRequestMsg(
          PermissionRequest.fromJson(payload as Map<String, dynamic>)),
      'ExecutionComplete' => ExecutionCompleteMsg(
          ExecutionSummary.fromJson(payload as Map<String, dynamic>)),
      'FileChanges' => FileChangesMsg(
          (payload as List<dynamic>)
              .map((e) => FileChange.fromJson(e as Map<String, dynamic>))
              .toList()),
      'ProjectList' => ProjectListMsg(
          ((payload as Map<String, dynamic>)['projects'] as List<dynamic>)
              .map((e) => ProjectInfo.fromJson(e as Map<String, dynamic>))
              .toList()),
      'History' => HistoryMsg(
          ((payload as Map<String, dynamic>)['sessions'] as List<dynamic>)
              .map((e) => SessionRecord.fromJson(e as Map<String, dynamic>))
              .toList()),
      'StatusUpdate' => StatusUpdateMsg(
          DaemonStatus.fromJson(payload as Map<String, dynamic>)),
      'Error' => ErrorMsg(
          code: (payload as Map<String, dynamic>)['code'] as String,
          message: payload['message'] as String),
      'Pong' => PongMsg(
          timestamp: (payload as Map<String, dynamic>)['timestamp'] as int,
          serverTime: payload['server_time'] as int),
      'PairResult' => PairResultMsg(
          success: (payload as Map<String, dynamic>)['success'] as bool,
          token: payload['token'] as String?,
          message: payload['message'] as String),
      'AuthResult' => AuthResultMsg(
          success: (payload as Map<String, dynamic>)['success'] as bool,
          message: payload['message'] as String),
      _ => throw FormatException('Unknown ServerMessage type: $type'),
    };
  }
}

class OutputChunkMsg extends ServerMessage {
  final OutputChunk chunk;
  const OutputChunkMsg(this.chunk);
}

class PermissionRequestMsg extends ServerMessage {
  final PermissionRequest request;
  const PermissionRequestMsg(this.request);
}

class ExecutionCompleteMsg extends ServerMessage {
  final ExecutionSummary summary;
  const ExecutionCompleteMsg(this.summary);
}

class FileChangesMsg extends ServerMessage {
  final List<FileChange> changes;
  const FileChangesMsg(this.changes);
}

class ProjectListMsg extends ServerMessage {
  final List<ProjectInfo> projects;
  const ProjectListMsg(this.projects);
}

class HistoryMsg extends ServerMessage {
  final List<SessionRecord> sessions;
  const HistoryMsg(this.sessions);
}

class StatusUpdateMsg extends ServerMessage {
  final DaemonStatus status;
  const StatusUpdateMsg(this.status);
}

class ErrorMsg extends ServerMessage {
  final String code;
  final String message;
  const ErrorMsg({required this.code, required this.message});
}

class PongMsg extends ServerMessage {
  final int timestamp;
  final int serverTime;
  const PongMsg({required this.timestamp, required this.serverTime});
}

class PairResultMsg extends ServerMessage {
  final bool success;
  final String? token;
  final String message;
  const PairResultMsg({
    required this.success,
    this.token,
    required this.message,
  });
}

class AuthResultMsg extends ServerMessage {
  final bool success;
  final String message;
  const AuthResultMsg({required this.success, required this.message});
}
