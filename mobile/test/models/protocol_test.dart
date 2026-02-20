import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:codeck_mobile/models/protocol.dart';

void main() {
  group('ClientMessage serialization', () {
    test('SendPrompt produces correct JSON', () {
      final msg = SendPromptMsg(PromptRequest(
        id: '550e8400-e29b-41d4-a716-446655440000',
        prompt: 'hello world',
        contextFiles: ['src/main.rs'],
        autoApprove: false,
      ));

      final json = msg.toJson();
      expect(json['type'], 'SendPrompt');
      expect(json['payload']['id'], '550e8400-e29b-41d4-a716-446655440000');
      expect(json['payload']['prompt'], 'hello world');
      expect(json['payload']['context_files'], ['src/main.rs']);
      expect(json['payload']['auto_approve'], false);
      expect(json['payload'].containsKey('project_path'), false);
    });

    test('SendPrompt with project_path', () {
      final msg = SendPromptMsg(PromptRequest(
        id: 'abc',
        prompt: 'fix bug',
        projectPath: '/home/user/project',
      ));

      final json = msg.toJson();
      expect(json['payload']['project_path'], '/home/user/project');
    });

    test('ListProjects is a unit variant (no payload)', () {
      const msg = ListProjectsMsg();
      final json = msg.toJson();
      expect(json, {'type': 'ListProjects'});
      expect(json.containsKey('payload'), false);
    });

    test('CancelExecution is a unit variant', () {
      const msg = CancelExecutionMsg();
      final json = msg.toJson();
      expect(json, {'type': 'CancelExecution'});
    });

    test('Ping has inline payload', () {
      const msg = PingMsg(1234567890);
      final json = msg.toJson();
      expect(json['type'], 'Ping');
      expect(json['payload'], {'timestamp': 1234567890});
    });

    test('PairRequest has inline payload', () {
      const msg = PairRequestMsg(code: '123456', deviceName: 'My Phone');
      final json = msg.toJson();
      expect(json['type'], 'PairRequest');
      expect(json['payload']['code'], '123456');
      expect(json['payload']['device_name'], 'My Phone');
    });

    test('Authenticate has inline payload', () {
      const msg = AuthenticateMsg('jwt.token.here');
      final json = msg.toJson();
      expect(json['type'], 'Authenticate');
      expect(json['payload']['token'], 'jwt.token.here');
    });

    test('SwitchProject has inline payload', () {
      const msg = SwitchProjectMsg('/home/user/project');
      final json = msg.toJson();
      expect(json['type'], 'SwitchProject');
      expect(json['payload']['path'], '/home/user/project');
    });

    test('GetHistory has inline payload', () {
      const msg = GetHistoryMsg(limit: 25);
      final json = msg.toJson();
      expect(json['type'], 'GetHistory');
      expect(json['payload']['limit'], 25);
    });

    test('PermissionResponse', () {
      final msg = PermissionResponseMsg(
        PermissionResponse(requestId: 'req-123', approved: true),
      );
      final json = msg.toJson();
      expect(json['type'], 'PermissionResponse');
      expect(json['payload']['request_id'], 'req-123');
      expect(json['payload']['approved'], true);
    });
  });

  group('ServerMessage deserialization', () {
    test('OutputChunk', () {
      final json = {
        'type': 'OutputChunk',
        'payload': {
          'session_id': 'sess-1',
          'content': 'Hello from Claude',
          'chunk_type': 'Stdout',
          'timestamp': '2024-01-01T00:00:00Z',
        },
      };

      final msg = ServerMessage.fromJson(json);
      expect(msg, isA<OutputChunkMsg>());
      final chunk = (msg as OutputChunkMsg).chunk;
      expect(chunk.sessionId, 'sess-1');
      expect(chunk.content, 'Hello from Claude');
      expect(chunk.chunkType, ChunkType.stdout);
    });

    test('PermissionRequest', () {
      final json = {
        'type': 'PermissionRequest',
        'payload': {
          'id': 'perm-1',
          'session_id': 'sess-1',
          'action': 'Edit file',
          'detail': 'src/main.rs',
          'risk_level': 'Medium',
          'timestamp': '2024-01-01T00:00:00Z',
        },
      };

      final msg = ServerMessage.fromJson(json);
      expect(msg, isA<PermissionRequestMsg>());
      final req = (msg as PermissionRequestMsg).request;
      expect(req.action, 'Edit file');
      expect(req.riskLevel, RiskLevel.medium);
    });

    test('ExecutionComplete', () {
      final json = {
        'type': 'ExecutionComplete',
        'payload': {
          'session_id': 'sess-1',
          'prompt': 'fix bug',
          'files_changed': [
            {
              'path': 'src/main.rs',
              'change_type': 'Modified',
              'diff': '@@ -1 +1 @@\n-old\n+new',
              'lines_added': 1,
              'lines_removed': 1,
            },
          ],
          'duration_ms': 5000,
          'success': true,
          'summary': 'Fixed the bug in main.rs',
        },
      };

      final msg = ServerMessage.fromJson(json);
      expect(msg, isA<ExecutionCompleteMsg>());
      final summary = (msg as ExecutionCompleteMsg).summary;
      expect(summary.success, true);
      expect(summary.filesChanged.length, 1);
      expect(summary.filesChanged[0].changeType, ChangeType.modified);
      expect(summary.durationMs, 5000);
    });

    test('FileChanges (vec payload)', () {
      final json = {
        'type': 'FileChanges',
        'payload': [
          {
            'path': 'new_file.rs',
            'change_type': 'Created',
            'lines_added': 10,
            'lines_removed': 0,
          },
          {
            'path': 'old_name.rs',
            'change_type': {'Renamed': {'from': 'original.rs'}},
            'lines_added': 0,
            'lines_removed': 0,
          },
        ],
      };

      final msg = ServerMessage.fromJson(json);
      expect(msg, isA<FileChangesMsg>());
      final changes = (msg as FileChangesMsg).changes;
      expect(changes.length, 2);
      expect(changes[0].changeType, ChangeType.created);
      expect(changes[1].changeType, ChangeType.renamed);
      expect(changes[1].renamedFrom, 'original.rs');
    });

    test('ProjectList', () {
      final json = {
        'type': 'ProjectList',
        'payload': {
          'projects': [
            {
              'path': '/home/user/project',
              'name': 'project',
              'last_used': '2024-01-01T00:00:00Z',
              'git_branch': 'main',
            },
          ],
        },
      };

      final msg = ServerMessage.fromJson(json);
      expect(msg, isA<ProjectListMsg>());
      final projects = (msg as ProjectListMsg).projects;
      expect(projects.length, 1);
      expect(projects[0].name, 'project');
      expect(projects[0].gitBranch, 'main');
    });

    test('History', () {
      final json = {
        'type': 'History',
        'payload': {
          'sessions': [
            {
              'id': 'sess-1',
              'prompt': 'hello',
              'timestamp': '2024-01-01T00:00:00Z',
              'files_changed': 3,
              'success': true,
            },
          ],
        },
      };

      final msg = ServerMessage.fromJson(json);
      expect(msg, isA<HistoryMsg>());
      final sessions = (msg as HistoryMsg).sessions;
      expect(sessions.length, 1);
      expect(sessions[0].filesChanged, 3);
    });

    test('StatusUpdate', () {
      final json = {
        'type': 'StatusUpdate',
        'payload': {
          'version': '0.1.0',
          'uptime_secs': 120,
          'active_project': '/home/user/project',
          'claude_code_running': false,
          'connected_devices': 1,
        },
      };

      final msg = ServerMessage.fromJson(json);
      expect(msg, isA<StatusUpdateMsg>());
      final status = (msg as StatusUpdateMsg).status;
      expect(status.version, '0.1.0');
      expect(status.uptimeSecs, 120);
      expect(status.claudeCodeRunning, false);
    });

    test('Error', () {
      final json = {
        'type': 'Error',
        'payload': {'code': 'AUTH_REQUIRED', 'message': 'Must authenticate'},
      };

      final msg = ServerMessage.fromJson(json);
      expect(msg, isA<ErrorMsg>());
      final err = msg as ErrorMsg;
      expect(err.code, 'AUTH_REQUIRED');
    });

    test('Pong', () {
      final json = {
        'type': 'Pong',
        'payload': {'timestamp': 42, 'server_time': 1234567890},
      };

      final msg = ServerMessage.fromJson(json);
      expect(msg, isA<PongMsg>());
      final pong = msg as PongMsg;
      expect(pong.timestamp, 42);
      expect(pong.serverTime, 1234567890);
    });

    test('PairResult success', () {
      final json = {
        'type': 'PairResult',
        'payload': {
          'success': true,
          'token': 'jwt.token.value',
          'message': 'Paired with My Phone',
        },
      };

      final msg = ServerMessage.fromJson(json);
      expect(msg, isA<PairResultMsg>());
      final result = msg as PairResultMsg;
      expect(result.success, true);
      expect(result.token, 'jwt.token.value');
    });

    test('PairResult failure (null token)', () {
      final json = {
        'type': 'PairResult',
        'payload': {
          'success': false,
          'token': null,
          'message': 'Invalid pairing code',
        },
      };

      final msg = ServerMessage.fromJson(json);
      expect(msg, isA<PairResultMsg>());
      final result = msg as PairResultMsg;
      expect(result.success, false);
      expect(result.token, isNull);
    });

    test('AuthResult', () {
      final json = {
        'type': 'AuthResult',
        'payload': {'success': true, 'message': 'Authenticated'},
      };

      final msg = ServerMessage.fromJson(json);
      expect(msg, isA<AuthResultMsg>());
      final result = msg as AuthResultMsg;
      expect(result.success, true);
    });
  });

  group('ChangeType serde', () {
    test('simple variants', () {
      expect(ChangeType.fromJson('Created'), (ChangeType.created, null));
      expect(ChangeType.fromJson('Modified'), (ChangeType.modified, null));
      expect(ChangeType.fromJson('Deleted'), (ChangeType.deleted, null));
    });

    test('Renamed with from field', () {
      final json = {'Renamed': {'from': 'old_name.rs'}};
      final (ct, from) = ChangeType.fromJson(json);
      expect(ct, ChangeType.renamed);
      expect(from, 'old_name.rs');
    });

    test('roundtrip for simple variants', () {
      for (final ct in [ChangeType.created, ChangeType.modified, ChangeType.deleted]) {
        final serialized = ct.toJson();
        final (deserialized, _) = ChangeType.fromJson(serialized);
        expect(deserialized, ct);
      }
    });

    test('roundtrip for Renamed', () {
      final serialized = ChangeType.renamed.toJson(renamedFrom: 'foo.rs');
      final (ct, from) = ChangeType.fromJson(serialized);
      expect(ct, ChangeType.renamed);
      expect(from, 'foo.rs');
    });
  });

  group('JSON encode/decode roundtrip', () {
    test('ClientMessage -> jsonEncode -> jsonDecode matches structure', () {
      final msg = SendPromptMsg(PromptRequest(
        id: 'test-id',
        prompt: 'hello',
      ));

      final encoded = jsonEncode(msg.toJson());
      final decoded = jsonDecode(encoded) as Map<String, dynamic>;

      expect(decoded['type'], 'SendPrompt');
      expect(decoded['payload']['id'], 'test-id');
      expect(decoded['payload']['prompt'], 'hello');
    });

    test('ServerMessage roundtrip through JSON string', () {
      const rawJson =
          '{"type":"StatusUpdate","payload":{"version":"0.1.0","uptime_secs":60,"active_project":null,"claude_code_running":true,"connected_devices":2}}';

      final decoded = jsonDecode(rawJson) as Map<String, dynamic>;
      final msg = ServerMessage.fromJson(decoded);

      expect(msg, isA<StatusUpdateMsg>());
      final status = (msg as StatusUpdateMsg).status;
      expect(status.version, '0.1.0');
      expect(status.claudeCodeRunning, true);
      expect(status.activeProject, isNull);
    });
  });
}
