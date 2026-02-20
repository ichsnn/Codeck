import 'package:flutter/material.dart';

import '../models/protocol.dart';

class DiffScreen extends StatefulWidget {
  final List<FileChange> changes;

  const DiffScreen({super.key, required this.changes});

  @override
  State<DiffScreen> createState() => _DiffScreenState();
}

class _DiffScreenState extends State<DiffScreen> {
  final Set<int> _expanded = {};

  int get _totalAdded =>
      widget.changes.fold(0, (sum, c) => sum + c.linesAdded);
  int get _totalRemoved =>
      widget.changes.fold(0, (sum, c) => sum + c.linesRemoved);

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(
        title: const Text('Changes'),
        actions: [
          Padding(
            padding: const EdgeInsets.only(right: 16),
            child: Center(
              child: Text.rich(
                TextSpan(children: [
                  TextSpan(
                    text: '+$_totalAdded',
                    style: const TextStyle(color: Colors.green, fontSize: 13),
                  ),
                  const TextSpan(text: ' / '),
                  TextSpan(
                    text: '-$_totalRemoved',
                    style: const TextStyle(color: Colors.red, fontSize: 13),
                  ),
                ]),
              ),
            ),
          ),
        ],
      ),
      body: widget.changes.isEmpty
          ? const Center(child: Text('No file changes'))
          : ListView.builder(
              itemCount: widget.changes.length,
              itemBuilder: (context, index) {
                final change = widget.changes[index];
                final isExpanded = _expanded.contains(index);
                return _FileChangeTile(
                  change: change,
                  isExpanded: isExpanded,
                  onToggle: change.diff != null
                      ? () => setState(() {
                            if (isExpanded) {
                              _expanded.remove(index);
                            } else {
                              _expanded.add(index);
                            }
                          })
                      : null,
                );
              },
            ),
    );
  }
}

class _FileChangeTile extends StatelessWidget {
  final FileChange change;
  final bool isExpanded;
  final VoidCallback? onToggle;

  const _FileChangeTile({
    required this.change,
    required this.isExpanded,
    this.onToggle,
  });

  (String letter, Color color) _badge(ChangeType type) => switch (type) {
        ChangeType.created => ('A', Colors.green),
        ChangeType.modified => ('M', Colors.blue),
        ChangeType.deleted => ('D', Colors.red),
        ChangeType.renamed => ('R', Colors.purple),
      };

  String _basename(String path) {
    final sep = path.lastIndexOf('/');
    return sep == -1 ? path : path.substring(sep + 1);
  }

  @override
  Widget build(BuildContext context) {
    final (letter, badgeColor) = _badge(change.changeType);

    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        InkWell(
          onTap: onToggle,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
            child: Row(
              children: [
                // Badge
                Container(
                  width: 24,
                  height: 24,
                  alignment: Alignment.center,
                  decoration: BoxDecoration(
                    color: badgeColor.withAlpha(40),
                    borderRadius: BorderRadius.circular(4),
                    border: Border.all(color: badgeColor.withAlpha(120)),
                  ),
                  child: Text(
                    letter,
                    style: TextStyle(
                      color: badgeColor,
                      fontSize: 12,
                      fontWeight: FontWeight.bold,
                    ),
                  ),
                ),
                const SizedBox(width: 12),
                // File name
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        _basename(change.path),
                        style: const TextStyle(
                          fontWeight: FontWeight.w600,
                          fontSize: 14,
                        ),
                      ),
                      Text(
                        change.path,
                        style: TextStyle(
                          color: Colors.grey[500],
                          fontSize: 11,
                        ),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ],
                  ),
                ),
                // Line stats
                if (change.linesAdded > 0 || change.linesRemoved > 0) ...[
                  Text(
                    '+${change.linesAdded}',
                    style: const TextStyle(color: Colors.green, fontSize: 12),
                  ),
                  const SizedBox(width: 4),
                  Text(
                    '-${change.linesRemoved}',
                    style: const TextStyle(color: Colors.red, fontSize: 12),
                  ),
                  const SizedBox(width: 8),
                ],
                // Expand chevron
                if (onToggle != null)
                  Icon(
                    isExpanded
                        ? Icons.expand_less
                        : Icons.expand_more,
                    size: 20,
                    color: Colors.grey[400],
                  ),
              ],
            ),
          ),
        ),
        if (isExpanded && change.diff != null)
          _DiffContent(diff: change.diff!),
        const Divider(height: 1),
      ],
    );
  }
}

class _DiffContent extends StatelessWidget {
  final String diff;
  const _DiffContent({required this.diff});

  @override
  Widget build(BuildContext context) {
    final lines = diff.split('\n');

    return Container(
      width: double.infinity,
      color: Colors.grey[900],
      padding: const EdgeInsets.only(bottom: 8),
      child: SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            for (final line in lines) _buildLine(line),
          ],
        ),
      ),
    );
  }

  Widget _buildLine(String line) {
    Color? bg;
    Color textColor = Colors.grey[300]!;

    if (line.startsWith('+++') || line.startsWith('---')) {
      bg = Colors.grey[800];
      textColor = Colors.grey[400]!;
    } else if (line.startsWith('@@')) {
      bg = Colors.blue.withAlpha(25);
      textColor = Colors.blue[300]!;
    } else if (line.startsWith('+')) {
      bg = Colors.green.withAlpha(25);
      textColor = Colors.green[300]!;
    } else if (line.startsWith('-')) {
      bg = Colors.red.withAlpha(25);
      textColor = Colors.red[300]!;
    }

    return Container(
      width: 2000, // wide enough for horizontal scroll
      color: bg,
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 1),
      child: Text(
        line,
        style: TextStyle(
          fontFamily: 'monospace',
          fontSize: 12,
          color: textColor,
        ),
      ),
    );
  }
}
