import 'package:flutter/material.dart';

import '../models/protocol.dart';

class PermissionDialog extends StatefulWidget {
  final PermissionRequest request;
  final void Function(bool approved) onRespond;

  const PermissionDialog({
    super.key,
    required this.request,
    required this.onRespond,
  });

  @override
  State<PermissionDialog> createState() => _PermissionDialogState();
}

class _PermissionDialogState extends State<PermissionDialog>
    with SingleTickerProviderStateMixin {
  AnimationController? _pulseController;
  Animation<double>? _pulseAnimation;

  @override
  void initState() {
    super.initState();
    if (widget.request.riskLevel == RiskLevel.critical) {
      _pulseController = AnimationController(
        vsync: this,
        duration: const Duration(milliseconds: 800),
      )..repeat(reverse: true);
      _pulseAnimation = Tween<double>(begin: 0.3, end: 1.0).animate(
        CurvedAnimation(parent: _pulseController!, curve: Curves.easeInOut),
      );
    }
  }

  @override
  void dispose() {
    _pulseController?.dispose();
    super.dispose();
  }

  IconData _riskIcon(RiskLevel level) => switch (level) {
        RiskLevel.low => Icons.visibility,
        RiskLevel.medium => Icons.edit_note,
        RiskLevel.high => Icons.terminal,
        RiskLevel.critical => Icons.warning_amber,
      };

  String _relativeTime(String isoTimestamp) {
    try {
      final ts = DateTime.parse(isoTimestamp);
      final diff = DateTime.now().toUtc().difference(ts);
      if (diff.inSeconds < 5) return 'just now';
      if (diff.inSeconds < 60) return '${diff.inSeconds}s ago';
      if (diff.inMinutes < 60) return '${diff.inMinutes}m ago';
      return '${diff.inHours}h ago';
    } catch (_) {
      return '';
    }
  }

  @override
  Widget build(BuildContext context) {
    final riskColor = switch (widget.request.riskLevel) {
      RiskLevel.low => Colors.green,
      RiskLevel.medium => Colors.orange,
      RiskLevel.high => Colors.deepOrange,
      RiskLevel.critical => Colors.red,
    };

    final isHighRisk = widget.request.riskLevel == RiskLevel.high ||
        widget.request.riskLevel == RiskLevel.critical;

    final relTime = _relativeTime(widget.request.timestamp);

    Widget content = Padding(
      padding: EdgeInsets.only(
        bottom: MediaQuery.of(context).viewInsets.bottom,
        left: 16,
        right: 16,
        top: 24,
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          // Header row
          Row(
            children: [
              Icon(_riskIcon(widget.request.riskLevel), color: riskColor),
              const SizedBox(width: 8),
              Text(
                'Permission Request',
                style: Theme.of(context).textTheme.titleMedium,
              ),
              const Spacer(),
              Chip(
                label: Text(
                  widget.request.riskLevel.name.toUpperCase(),
                  style: TextStyle(color: riskColor, fontSize: 11),
                ),
                side: BorderSide(color: riskColor),
                backgroundColor: riskColor.withAlpha(25),
              ),
            ],
          ),
          // Warning banner for high/critical
          if (isHighRisk) ...[
            const SizedBox(height: 12),
            Container(
              width: double.infinity,
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
              decoration: BoxDecoration(
                color: riskColor.withAlpha(30),
                borderRadius: BorderRadius.circular(8),
                border: Border.all(color: riskColor.withAlpha(80)),
              ),
              child: Row(
                children: [
                  Icon(Icons.warning, color: riskColor, size: 18),
                  const SizedBox(width: 8),
                  Expanded(
                    child: Text(
                      widget.request.riskLevel == RiskLevel.critical
                          ? 'Critical action — review carefully before approving'
                          : 'High-risk action — proceed with caution',
                      style: TextStyle(color: riskColor, fontSize: 12),
                    ),
                  ),
                ],
              ),
            ),
          ],
          const SizedBox(height: 16),
          // Action text
          Text(
            widget.request.action,
            style: Theme.of(context).textTheme.bodyLarge?.copyWith(
                  fontWeight: FontWeight.w600,
                ),
          ),
          const SizedBox(height: 8),
          // Detail box
          Container(
            width: double.infinity,
            padding: const EdgeInsets.all(12),
            decoration: BoxDecoration(
              color: Colors.grey[900],
              borderRadius: BorderRadius.circular(8),
            ),
            child: Text(
              widget.request.detail,
              style: const TextStyle(
                fontFamily: 'monospace',
                fontSize: 13,
              ),
            ),
          ),
          // Timestamp
          if (relTime.isNotEmpty) ...[
            const SizedBox(height: 6),
            Text(
              relTime,
              style: TextStyle(
                color: Colors.grey[500],
                fontSize: 11,
              ),
            ),
          ],
          const SizedBox(height: 24),
          // Action buttons
          Row(
            children: [
              Expanded(
                child: OutlinedButton(
                  onPressed: () => widget.onRespond(false),
                  style: OutlinedButton.styleFrom(
                    foregroundColor: Colors.red,
                    side: const BorderSide(color: Colors.red),
                  ),
                  child: const Text('Reject'),
                ),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: FilledButton(
                  onPressed: () => widget.onRespond(true),
                  style: FilledButton.styleFrom(
                    backgroundColor: Colors.green,
                  ),
                  child: const Text('Approve'),
                ),
              ),
            ],
          ),
          const SizedBox(height: 16),
        ],
      ),
    );

    // Pulse border for critical risk
    if (_pulseAnimation != null) {
      content = AnimatedBuilder(
        animation: _pulseAnimation!,
        builder: (context, child) => Container(
          decoration: BoxDecoration(
            border: Border.all(
              color: Colors.red.withAlpha((_pulseAnimation!.value * 255).toInt()),
              width: 2,
            ),
            borderRadius: BorderRadius.circular(16),
          ),
          child: child,
        ),
        child: content,
      );
    }

    return content;
  }
}
