import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../models/protocol.dart';
import '../providers/connection_provider.dart';
import '../providers/daemon_provider.dart';
import '../widgets/connection_badge.dart';

class ProjectsScreen extends ConsumerStatefulWidget {
  const ProjectsScreen({super.key});

  @override
  ConsumerState<ProjectsScreen> createState() => _ProjectsScreenState();
}

class _ProjectsScreenState extends ConsumerState<ProjectsScreen> {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      ref.read(wsClientProvider).listProjects();
    });
  }

  @override
  Widget build(BuildContext context) {
    final projects = ref.watch(projectListProvider);
    final status = ref.watch(daemonStatusProvider);
    final activeProject = status?.activeProject;

    return Scaffold(
      appBar: AppBar(
        title: const Text('Projects'),
        actions: const [ConnectionBadge(), SizedBox(width: 8)],
      ),
      body: projects.isEmpty
          ? const Center(child: Text('No projects configured'))
          : ListView.builder(
              itemCount: projects.length,
              itemBuilder: (context, index) => _ProjectTile(
                project: projects[index],
                isActive: projects[index].path == activeProject,
                onTap: () => _switchProject(projects[index].path),
              ),
            ),
    );
  }

  void _switchProject(String path) {
    ref.read(wsClientProvider).switchProject(path);
    ScaffoldMessenger.of(context).showSnackBar(
      SnackBar(content: Text('Switched to $path')),
    );
  }
}

class _ProjectTile extends StatelessWidget {
  final ProjectInfo project;
  final bool isActive;
  final VoidCallback onTap;

  const _ProjectTile({
    required this.project,
    required this.isActive,
    required this.onTap,
  });

  String _relativeTime(String? timestamp) {
    if (timestamp == null) return '';
    try {
      final dt = DateTime.parse(timestamp);
      final diff = DateTime.now().difference(dt);
      if (diff.inDays > 0) return '${diff.inDays}d ago';
      if (diff.inHours > 0) return '${diff.inHours}h ago';
      if (diff.inMinutes > 0) return '${diff.inMinutes}m ago';
      return 'just now';
    } catch (_) {
      return '';
    }
  }

  @override
  Widget build(BuildContext context) {
    return ListTile(
      selected: isActive,
      leading: Icon(
        Icons.folder,
        color: isActive
            ? Theme.of(context).colorScheme.primary
            : null,
      ),
      title: Text(project.name),
      subtitle: Text(
        project.path,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
      ),
      trailing: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (project.gitBranch != null)
            Chip(
              label: Text(
                project.gitBranch!,
                style: const TextStyle(fontSize: 11),
              ),
              padding: EdgeInsets.zero,
              visualDensity: VisualDensity.compact,
            ),
          if (project.lastUsed != null) ...[
            const SizedBox(width: 8),
            Text(
              _relativeTime(project.lastUsed),
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ],
        ],
      ),
      onTap: onTap,
    );
  }
}
