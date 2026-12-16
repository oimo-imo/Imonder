import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../core/native_core.dart';

/// Longest side (in physical pixels) the software renderer draws at full quality. The real size
/// adapts to how long frames take (see `_adapt`), so slower devices still stay smooth.
const _maxRenderSide = 2600;
const _minQuality = 0.35;

class ModelViewportController {
  _ViewportState? _state;

  /// Camera (yaw, pitch) in radians; the view gizmo listens to this.
  final ValueNotifier<(double, double)> angles = ValueNotifier((-0.7, 0.5));

  /// Core status bits: 1 can undo, 2 can redo, 4 has selection, 8 adjustable operation active,
  /// bits 4-5 select mode (0 vertex, 1 edge, 2 face).
  final ValueNotifier<int> status = ValueNotifier(2 << 4);

  /// (min, max, current, isInteger) of the operation that can still be adjusted.
  final ValueNotifier<(double, double, double, bool)?> opRange = ValueNotifier(null);

  bool _editMode = false;
  int _selectMode = 2;
  int _tool = 0;

  void _attach(_ViewportState s) {
    _state = s;
    s._core.setEditMode(_editMode);
    s._core.setSelectMode(_selectMode);
    s._core.setTool(_tool);
    s._changed();
  }

  void snapView(int preset) => _state?._snap(preset);
  void snapAxis(int axis) => _state?._snapAxis(axis);
  void orbit(double dx, double dy) => _state?._orbit(dx, dy);

  void setEditMode(bool on) {
    _editMode = on;
    _state?._core.setEditMode(on);
    _state?._changed();
  }

  void setSelectMode(int mode) {
    _selectMode = mode;
    _state?._core.setSelectMode(mode);
    _state?._changed();
  }

  /// 0 move, 1 rotate, 2 scale, 3 loop cut.
  void setTool(int tool) {
    _tool = tool;
    _state?._core.setTool(tool);
    _state?._changed();
  }

  void selectAll() {
    _state?._core.selectAll();
    _state?._changed();
  }

  /// Runs an operation (0 extrude, 1 inset, 2 loop cut, 3 bevel, 4 merge, 5 delete).
  /// False if it does not apply to the current selection.
  bool runOp(int kind) {
    final ok = _state?._core.opBegin(kind) ?? false;
    _state?._changed();
    return ok;
  }

  void adjustOp(double value) {
    _state?._core.opAdjust(value);
    _state?._changed();
  }

  // ---------------------------------------------------------------- objects --

  List<SceneObject> objects() => _state?._core.objects() ?? const [];

  /// 0 cube, 1 plane, 2 cylinder, 3 cone, 4 sphere, 5 torus.
  void addObject(int kind) => _run((c) => c.addObject(kind));
  void duplicateObject() => _run((c) => c.duplicateObject());
  void deleteObject() => _run((c) => c.deleteObject());
  void selectObject(int index) => _run((c) => c.selectObject(index));
  void toggleObject(int index) => _run((c) => c.toggleObject(index));
  void selectAllObjects() => _run((c) => c.selectAllObjects());

  /// Groups (true) or ungroups (false) the selected objects; false if nothing changed.
  bool groupObjects(bool on) {
    var ok = false;
    _run((c) => ok = c.groupObjects(on));
    return ok;
  }

  /// When on, taps add to (or take from) the selection instead of replacing it.
  bool addSelect = false;
  void setObjectVisible(int index, bool visible) => _run((c) => c.setVisible(index, visible));

  void _run(void Function(NativeCore) f) {
    final s = _state;
    if (s == null) return;
    f(s._core);
    s._changed();
  }

  // ------------------------------------------------------------------- files --

  /// Changes whenever the work changes (not for camera moves).
  int get revision => _state?._core.revision() ?? 0;

  Uint8List? saveBytes() => _state?._core.save();

  bool loadBytes(Uint8List data) {
    final s = _state;
    if (s == null) return false;
    final ok = s._core.load(data);
    s._core.setEditMode(false);
    _editMode = false;
    s._changed();
    return ok;
  }

  void setSnap(bool on) => _run((c) => c.setSnap(on));

  void setLocalAxes(bool on) => _run((c) => c.setLocalAxes(on));

  List<SavedViewInfo> views() => _state?._core.views() ?? const [];

  int viewSave(String name, {double aspect = 0, bool replace = false}) {
    var i = -1;
    _run((c) => i = c.viewSave(name, aspect: aspect, replace: replace));
    return i;
  }

  /// Jumps to a saved view; returns the capture aspect it was saved with (0 if none).
  double? viewApply(int index) {
    double? a;
    _run((c) => a = c.viewApply(index));
    _state?._syncAngles();
    return a;
  }

  void viewDelete(int index) => _run((c) => c.viewDelete(index));
  void viewRename(int index, String name) => _run((c) => c.viewRename(index, name));

  /// Adds a character (see `characters.dart`); false if it is not available.
  bool addCharacter(String id) {
    var ok = false;
    _run((c) => ok = c.addCharacter(id));
    return ok;
  }

  /// Pose mode: resets the selected bone, or the whole pose with [all].
  bool poseReset({bool all = false}) {
    var ok = false;
    _run((c) => ok = c.poseReset(all: all));
    return ok;
  }

  /// Pose mode: the selected bone's name, or null.
  String? poseBone() => _state?._core.poseBone();

  void setMannequin(bool on) => _run((c) => c.setMannequin(on));

  List<ModifierInfo> modifiers() => _state?._core.modifiers() ?? const [];

  int modifierAdd(int kind) {
    var i = -1;
    _run((c) => i = c.modifierAdd(kind));
    return i;
  }

  void modifierSet(int index, int param, double value) => _run((c) => c.modifierSet(index, param, value));
  void modifierFinish(int index, {required bool apply}) => _run((c) => c.modifierFinish(index, apply: apply));

  /// The model as `.glb` (default) or `.obj`.
  Uint8List? exportModel({required bool obj, bool selectedOnly = false}) =>
      _state?._core.exportModel(obj: obj, selectedOnly: selectedOnly);

  /// The visible objects, for saving as a preset.
  Uint8List? presetBytes() => _state?._core.visibleBytes();

  /// Adds a preset's objects to the work.
  bool insertPreset(Uint8List data) {
    var ok = false;
    _run((c) => ok = c.insert(data));
    return ok;
  }

  void newWork() {
    _state?._core.newWork();
    _editMode = false;
    _state?._changed();
  }

  /// PNG thumbnail of the whole work, for the gallery.
  Future<Uint8List?> thumbnailPng({int size = 320}) async {
    final rgba = _state?._core.thumbnail(size, size);
    if (rgba == null) return null;
    final done = Completer<ui.Image>();
    ui.decodeImageFromPixels(rgba, size, size, ui.PixelFormat.rgba8888, done.complete);
    final img = await done.future;
    final data = await img.toByteData(format: ui.ImageByteFormat.png);
    img.dispose();
    return data?.buffer.asUint8List();
  }

  // ----------------------------------------------------------------- capture --

  bool _capturing = false;
  bool get capturing => _capturing;

  /// Logical size of the viewport (the frame rectangle is measured against it).
  Size get viewSize => _state?._size ?? Size.zero;

  void setOrtho(bool on) => _run((c) => c.setOrtho(on));

  void setCapture(bool on, {bool grid = true, bool edges = true}) {
    _capturing = on;
    _run((c) => c.setCapture(on, grid: grid, edges: edges));
    _state?._syncAngles();
  }

  (double, double, double, double) _norm(Rect r) {
    final s = viewSize;
    return (r.left / s.width, r.top / s.height, r.right / s.width, r.bottom / s.height);
  }

  /// Applies a capture preset framed to [frame] (logical px inside the viewport).
  void applyPreset(int preset, Rect frame) {
    final s = viewSize;
    if (s.isEmpty) return;
    _run((c) => c.applyPreset(preset, s.width / s.height, _norm(frame)));
    _state?._syncAngles();
  }

  /// Zooms so everything fits in [frame], keeping the current direction.
  void frameAll(Rect frame) {
    final s = viewSize;
    if (s.isEmpty) return;
    _run((c) => c.frameAll(s.width / s.height, _norm(frame)));
  }

  /// PNG of exactly what [frame] shows, [longSide] pixels on its longer side.
  Future<Uint8List?> exportPng(Rect frame, int longSide, {bool transparent = false}) async {
    final s = viewSize;
    final core = _state?._core;
    if (core == null || s.isEmpty || frame.isEmpty) return null;
    final k = longSide / math.max(frame.width, frame.height);
    final w = math.max(1, (frame.width * k).round()), h = math.max(1, (frame.height * k).round());
    // Lines keep the thickness they have on screen relative to the frame.
    final rgba = core.renderExport(w, h, k, s.width / s.height, _norm(frame), transparent: transparent);
    if (rgba == null) return null;
    final done = Completer<ui.Image>();
    ui.decodeImageFromPixels(rgba, w, h, ui.PixelFormat.rgba8888, done.complete);
    final img = await done.future;
    final data = await img.toByteData(format: ui.ImageByteFormat.png);
    img.dispose();
    return data?.buffer.asUint8List();
  }

  void undo() {
    _state?._core.undo();
    _state?._changed();
  }

  void redo() {
    _state?._core.redo();
    _state?._changed();
  }
}

/// 3D viewport: draws frames from the Rust core and maps fingers / mouse to the camera.
///
/// Touch: 1 finger orbit, 2 fingers pan + pinch zoom, tap selects (edit mode),
/// 2-finger tap undo, 3-finger tap redo, drag a move handle to move the selection.
/// Mouse: left/middle drag orbit, Shift+drag or right drag pan, wheel zoom,
/// click selects (Shift adds).
class ModelViewport extends StatefulWidget {
  const ModelViewport({super.key, this.controller});
  final ModelViewportController? controller;

  @override
  State<ModelViewport> createState() => _ViewportState();
}

class _ViewportState extends State<ModelViewport> {
  late final NativeCore _core = NativeCore();
  final Map<int, Offset> _pointers = {};
  ui.Image? _image;
  Size _size = Size.zero;
  double _dpr = 1;
  bool _rendering = false;
  bool _dirty = true;

  @override
  void initState() {
    super.initState();
    widget.controller?._attach(this);
  }

  @override
  void dispose() {
    widget.controller?._state = null;
    _image?.dispose();
    _core.dispose();
    super.dispose();
  }

  void _orbit(double dx, double dy) {
    _core.orbit(dx, dy);
    _requestFrame();
  }

  /// Something other than the camera changed (selection, mesh, mode).
  void _changed() {
    final c = widget.controller;
    if (c != null) {
      final st = _core.status();
      c.status.value = st;
      c.opRange.value = st & 8 != 0 ? _core.opRange() : null;
    }
    _requestFrame();
  }

  void _syncAngles() {
    widget.controller?.angles.value = _core.angles();
    _requestFrame();
  }

  void _snap(int preset) {
    _core.snapView(preset);
    _requestFrame();
  }

  void _snapAxis(int axis) {
    _core.snapAxis(axis);
    _requestFrame();
  }

  double _quality = 0.75; // starts a little below the maximum; it grows while frames are fast
  double _avgMs = 8;

  /// Keeps frames under ~20 ms: shrink the render size when slow, grow it back when there is headroom.
  void _adapt(double ms) {
    _avgMs = _avgMs * 0.8 + ms * 0.2;
    if (_avgMs > 20 && _quality > _minQuality) {
      _quality = math.max(_minQuality, _quality * 0.85);
      _avgMs = 14;
    } else if (_avgMs < 8 && _quality < 1.0) {
      _quality = math.min(1.0, _quality * 1.1);
      _avgMs = 12;
    }
  }

  void _requestFrame() {
    widget.controller?.angles.value = _core.angles();
    _dirty = true;
    if (_rendering || _size.isEmpty) return;
    scheduleMicrotask(_renderFrame);
  }

  Future<void> _renderFrame() async {
    if (_rendering || !_dirty || !mounted) return;
    _rendering = true;
    _dirty = false;
    final k = math.min(1.0, _maxRenderSide * _quality / (math.max(_size.width, _size.height) * _dpr));
    final w = math.max(1, (_size.width * _dpr * k).round());
    final h = math.max(1, (_size.height * _dpr * k).round());
    final clock = Stopwatch()..start();
    final pixels = _core.render(w, h, _dpr * k);
    _adapt(clock.elapsedMicroseconds / 1000);
    if (pixels != null) {
      final c = Completer<ui.Image>();
      ui.decodeImageFromPixels(pixels, w, h, ui.PixelFormat.rgba8888, c.complete);
      final img = await c.future;
      if (!mounted) {
        img.dispose();
        return;
      }
      final old = _image;
      setState(() => _image = img);
      old?.dispose();
    }
    _rendering = false;
    if (_dirty) _requestFrame();
  }

  // ---------------------------------------------------------------- input --

  static const _tapSlop = 14.0; // logical px of total travel that still counts as a tap
  static const _tapTime = Duration(milliseconds: 300);

  int _maxPointers = 0;
  double _travel = 0;
  Duration _downAt = Duration.zero;
  bool _handleDrag = false;
  bool _primaryButton = true;
  Offset _lastUp = Offset.zero;

  Offset _norm(Offset p) => Offset(p.dx / math.max(_size.width, 1), p.dy / math.max(_size.height, 1));

  void _down(PointerDownEvent e) {
    if (_pointers.isEmpty) {
      _maxPointers = 0;
      _travel = 0;
      _downAt = e.timeStamp;
      _handleDrag = false;
      _primaryButton = e.kind != PointerDeviceKind.mouse || (e.buttons & kPrimaryMouseButton) != 0;
      if (_primaryButton) {
        final n = _norm(e.localPosition);
        _handleDrag = _core.dragBegin(n.dx, n.dy);
        if (_handleDrag) _changed();
      }
    }
    _pointers[e.pointer] = e.localPosition;
    _maxPointers = math.max(_maxPointers, _pointers.length);
  }

  void _up(PointerEvent e) {
    final pos = _pointers.remove(e.pointer);
    if (pos != null) _lastUp = pos;
    if (_pointers.isNotEmpty) return;
    final quick = e is PointerUpEvent && _travel < _tapSlop && e.timeStamp - _downAt < _tapTime;
    if (_handleDrag) {
      _core.dragEnd();
      _handleDrag = false;
      _changed();
    } else if (quick) {
      if (_maxPointers == 1 && _primaryButton) {
        final n = _norm(_lastUp);
        _core.tap(n.dx, n.dy, add: HardwareKeyboard.instance.isShiftPressed || (widget.controller?.addSelect ?? false));
        _changed();
      } else if (_maxPointers == 2 && !(widget.controller?.capturing ?? false)) {
        widget.controller?.undo();
      } else if (_maxPointers == 3 && !(widget.controller?.capturing ?? false)) {
        widget.controller?.redo();
      }
    }
  }

  void _move(PointerMoveEvent e) {
    final prev = _pointers[e.pointer];
    if (prev == null) return;
    final h = math.max(_size.height, 1.0);
    _travel += (e.localPosition - prev).distance;

    if (_handleDrag) {
      final d = e.localPosition - prev;
      _core.dragUpdate(d.dx / math.max(_size.width, 1), d.dy / h);
      _pointers[e.pointer] = e.localPosition;
      _requestFrame();
      return;
    }

    if (e.kind == PointerDeviceKind.mouse) {
      final d = e.localPosition - prev;
      final shift = HardwareKeyboard.instance.isShiftPressed;
      final pan = (e.buttons & kSecondaryMouseButton) != 0 || shift;
      if (pan) {
        _core.pan(d.dx / h, d.dy / h);
      } else {
        _core.orbit(d.dx * 0.008, d.dy * 0.008);
      }
    } else if (_pointers.length == 1) {
      final d = e.localPosition - prev;
      _core.orbit(d.dx * 0.008, d.dy * 0.008);
    } else if (_pointers.length == 2) {
      final before = _pointers.values.toList();
      _pointers[e.pointer] = e.localPosition;
      final after = _pointers.values.toList();
      final c0 = (before[0] + before[1]) / 2, c1 = (after[0] + after[1]) / 2;
      final d0 = (before[0] - before[1]).distance, d1 = (after[0] - after[1]).distance;
      final dc = c1 - c0;
      _core.pan(dc.dx / h, dc.dy / h);
      if (d0 > 8 && d1 > 8) _core.zoom(d1 / d0);
    }
    _pointers[e.pointer] = e.localPosition;
    _requestFrame();
  }

  void _signal(PointerSignalEvent e) {
    if (e is PointerScrollEvent) {
      _core.zoom(math.exp(-e.scrollDelta.dy * 0.0015));
      _requestFrame();
    }
  }

  @override
  Widget build(BuildContext context) {
    _dpr = MediaQuery.devicePixelRatioOf(context);
    return LayoutBuilder(builder: (context, c) {
      final size = Size(c.maxWidth, c.maxHeight);
      if (size != _size) {
        _size = size;
        WidgetsBinding.instance.addPostFrameCallback((_) => _requestFrame());
      }
      return Listener(
        behavior: HitTestBehavior.opaque,
        onPointerDown: _down,
        onPointerMove: _move,
        onPointerUp: _up,
        onPointerCancel: _up,
        onPointerSignal: _signal,
        child: ColoredBox(
          color: const Color(0xFF1E1E21),
          child: _image == null
              ? const SizedBox.expand()
              : RawImage(
                  image: _image,
                  fit: BoxFit.fill,
                  filterQuality: FilterQuality.medium,
                  width: size.width,
                  height: size.height,
                ),
        ),
      );
    });
  }
}
