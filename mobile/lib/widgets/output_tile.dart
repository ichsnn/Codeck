import 'package:flutter/material.dart';

import '../models/protocol.dart';

class OutputTile extends StatelessWidget {
  final OutputChunk chunk;

  const OutputTile({super.key, required this.chunk});

  @override
  Widget build(BuildContext context) {
    final (color, prefix) = switch (chunk.chunkType) {
      ChunkType.stdout => (Colors.white, null),
      ChunkType.stderr => (Colors.red[300]!, null),
      ChunkType.thinking => (Colors.blue[300]!, 'thinking'),
      ChunkType.code => (Colors.green[300]!, null),
      ChunkType.system => (Colors.grey[400]!, 'system'),
    };

    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 1),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (prefix != null) ...[
            Text(
              '[$prefix] ',
              style: TextStyle(
                fontFamily: 'monospace',
                fontSize: 13,
                color: color.withAlpha(150),
              ),
            ),
          ],
          Expanded(
            child: Text(
              chunk.content,
              style: TextStyle(
                fontFamily: 'monospace',
                fontSize: 13,
                color: color,
              ),
            ),
          ),
        ],
      ),
    );
  }
}
