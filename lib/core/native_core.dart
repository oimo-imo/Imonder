import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

typedef _Create = Pointer<Void> Function();
typedef _Destroy = void Function(Pointer<Void>);
typedef _Vec2 = void Function(Pointer<Void>, double, double);
typedef _Vec1 = void Function(Pointer<Void>, double);
typedef _Int1 = void Function(Pointer<Void>, int);
typedef _Angles = void Function(Pointer<Void>, Pointer<Float>);
typedef _Flag = void Function(Pointer<Void>, int);
typedef _Tap = int Function(Pointer<Void>, double, double, int);
typedef _Pt = int Function(Pointer<Void>, double, double);
typedef _Query = int Function(Pointer<Void>);
typedef _Op = int Function(Pointer<Void>, int);
typedef _OpAdjust = int Function(Pointer<Void>, double);
typedef _OpRange = int Function(Pointer<Void>, Pointer<Float>);
typedef _Void = void Function(Pointer<Void>);
typedef _Bytes = Pointer<Uint8> Function(Pointer<Void>, Pointer<Uint32>);
typedef _FreeBytes = void Function(Pointer<Uint8>, int);
typedef _Load = int Function(Pointer<Void>, Pointer<Uint8>, int);
typedef _SetVisible = int Function(Pointer<Void>, int, int);
typedef _Revision = int Function(Pointer<Void>);
typedef _Thumb = int Function(Pointer<Void>, int, int, Pointer<Uint8>);
typedef _Capture = void Function(Pointer<Void>, int, int, int);
typedef _Preset = int Function(Pointer<Void>, int, double, double, double, double, double);
typedef _Export2 = Pointer<Uint8> Function(Pointer<Void>, int, int, Pointer<Uint32>);
typedef _ModSet = int Function(Pointer<Void>, int, int, double);
typedef _ModFinish = int Function(Pointer<Void>, int, int);
typedef _ViewSave = int Function(Pointer<Void>, Pointer<Uint8>, int, double, int);
typedef _ViewApply = double Function(Pointer<Void>, int);
typedef _ViewRename = int Function(Pointer<Void>, int, Pointer<Uint8>, int);
typedef _FrameAll = void Function(Pointer<Void>, double, double, double, double, double);
typedef _Export = int Function(Pointer<Void>, int, int, double, double, double, double, double, double, int, Pointer<Uint8>);

/// One modifier of the active object's stack.
class ModifierInfo {
  ModifierInfo.fromJson(Map<String, dynamic> j)
      : kind = j['kind'] as String,
        enabled = j['enabled'] as bool,
        merge = j['merge'] as bool,
        axes = j['kind'] == 'mirror' ? (j['axes'] as List).cast<bool>() : const [false, false, false],
        count = (j['count'] as num?)?.toInt() ?? 0,
        spacing = (j['spacing'] as num?)?.toDouble() ?? 0,
        axis = (j['axis'] as num?)?.toInt() ?? 0;

  /// 'mirror' or 'array'.
  final String kind;
  final bool enabled;
  final bool merge;

  /// Mirror: which axes reflect.
  final List<bool> axes;

  /// Array: copies, spacing (1 = touching), direction axis.
  final int count;
  final double spacing;
  final int axis;
}

/// A camera position saved in the work.
class SavedViewInfo {
  const SavedViewInfo(this.name, this.ortho, this.aspect);
  final String name;
  final bool ortho;

  /// Capture frame width / height when saved; 0 if saved while editing.
  final double aspect;
}

/// One entry of the scene list.
class SceneObject {
  const SceneObject(this.name, this.visible, this.active, {this.selected = false, this.group = 0});
  final String name;
  final bool visible;
  final bool active;
  final bool selected;

  /// Objects with the same non-zero group are selected together.
  final int group;
}
typedef _Render = int Function(Pointer<Void>, int, int, double, Pointer<Uint8>);
typedef _Register = int Function(Pointer<Uint8>, int, Pointer<Uint8>, int);
typedef _AddCharacter = int Function(Pointer<Void>, Pointer<Uint8>, int);

/// Makes a character (`.glb` bytes) available to every core under [id]. Works that use it
/// can only be opened once it is registered.
bool registerCharacter(String id, Uint8List data, [DynamicLibrary? lib]) {
  final l = lib ?? _open();
  final f = l.lookupFunction<Int32 Function(Pointer<Uint8>, Uint32, Pointer<Uint8>, Uint32), _Register>(
      'imonder_register_character');
  final idBytes = utf8.encode(id);
  final pid = malloc<Uint8>(idBytes.length + 1);
  final pdata = malloc<Uint8>(data.isEmpty ? 1 : data.length);
  try {
    pid.asTypedList(idBytes.length).setAll(0, idBytes);
    pdata.asTypedList(data.length).setAll(0, data);
    return f(pid, idBytes.length, pdata, data.length) == 1;
  } finally {
    malloc.free(pid);
    malloc.free(pdata);
  }
}

/// Tests point this at the freshly built library instead of the platform default.
String? debugLibraryPath;

DynamicLibrary _open() {
  if (debugLibraryPath != null) return DynamicLibrary.open(debugLibraryPath!);
  if (Platform.isAndroid) return DynamicLibrary.open('libimonder_core.so');
  if (Platform.isWindows) return DynamicLibrary.open('imonder_core.dll');
  if (Platform.isMacOS) return DynamicLibrary.open('libimonder_core.dylib');
  return DynamicLibrary.open('libimonder_core.so');
}

/// Thin Dart wrapper over the Rust core's C ABI (see rust/src/lib.rs).
class NativeCore {
  NativeCore([DynamicLibrary? lib]) {
    final l = lib ?? _open();
    _destroy = l.lookupFunction<Void Function(Pointer<Void>), _Destroy>('imonder_destroy');
    _orbit = l.lookupFunction<Void Function(Pointer<Void>, Float, Float), _Vec2>('imonder_orbit');
    _pan = l.lookupFunction<Void Function(Pointer<Void>, Float, Float), _Vec2>('imonder_pan');
    _zoom = l.lookupFunction<Void Function(Pointer<Void>, Float), _Vec1>('imonder_zoom');
    _snap = l.lookupFunction<Void Function(Pointer<Void>, Int32), _Int1>('imonder_snap_view');
    _snapAxis = l.lookupFunction<Void Function(Pointer<Void>, Int32), _Int1>('imonder_snap_axis');
    _angles = l.lookupFunction<Void Function(Pointer<Void>, Pointer<Float>), _Angles>('imonder_get_angles');
    _setEditMode = l.lookupFunction<Void Function(Pointer<Void>, Int32), _Flag>('imonder_set_edit_mode');
    _setSelectMode = l.lookupFunction<Void Function(Pointer<Void>, Int32), _Flag>('imonder_set_select_mode');
    _setTool = l.lookupFunction<Void Function(Pointer<Void>, Int32), _Flag>('imonder_set_tool');
    _selectAll = l.lookupFunction<Void Function(Pointer<Void>), _Void>('imonder_select_all');
    _opBegin = l.lookupFunction<Int32 Function(Pointer<Void>, Int32), _Op>('imonder_op_begin');
    _opAdjust = l.lookupFunction<Int32 Function(Pointer<Void>, Float), _OpAdjust>('imonder_op_adjust');
    _opRange = l.lookupFunction<Int32 Function(Pointer<Void>, Pointer<Float>), _OpRange>('imonder_op_range');
    _opCommit = l.lookupFunction<Void Function(Pointer<Void>), _Void>('imonder_op_commit');
    _tap = l.lookupFunction<Int32 Function(Pointer<Void>, Float, Float, Int32), _Tap>('imonder_tap');
    _dragBegin = l.lookupFunction<Int32 Function(Pointer<Void>, Float, Float), _Pt>('imonder_drag_begin');
    _dragUpdate = l.lookupFunction<Void Function(Pointer<Void>, Float, Float), _Vec2>('imonder_drag_update');
    _dragEnd = l.lookupFunction<Void Function(Pointer<Void>), _Destroy>('imonder_drag_end');
    _undo = l.lookupFunction<Int32 Function(Pointer<Void>), _Query>('imonder_undo');
    _redo = l.lookupFunction<Int32 Function(Pointer<Void>), _Query>('imonder_redo');
    _status = l.lookupFunction<Int32 Function(Pointer<Void>), _Query>('imonder_status');
    _addObject = l.lookupFunction<Int32 Function(Pointer<Void>, Int32), _Op>('imonder_add_object');
    _duplicateObject = l.lookupFunction<Int32 Function(Pointer<Void>), _Query>('imonder_duplicate_object');
    _deleteObject = l.lookupFunction<Int32 Function(Pointer<Void>), _Query>('imonder_delete_object');
    _selectObject = l.lookupFunction<Int32 Function(Pointer<Void>, Int32), _Op>('imonder_select_object');
    _setVisible = l.lookupFunction<Int32 Function(Pointer<Void>, Int32, Int32), _SetVisible>('imonder_set_visible');
    _sceneJson = l.lookupFunction<Pointer<Uint8> Function(Pointer<Void>, Pointer<Uint32>), _Bytes>('imonder_scene_json');
    _save = l.lookupFunction<Pointer<Uint8> Function(Pointer<Void>, Pointer<Uint32>), _Bytes>('imonder_save');
    _freeBytes = l.lookupFunction<Void Function(Pointer<Uint8>, Uint32), _FreeBytes>('imonder_free_bytes');
    _load = l.lookupFunction<Int32 Function(Pointer<Void>, Pointer<Uint8>, Uint32), _Load>('imonder_load');
    _newWork = l.lookupFunction<Void Function(Pointer<Void>), _Void>('imonder_new_work');
    _revision = l.lookupFunction<Uint64 Function(Pointer<Void>), _Revision>('imonder_revision');
    _thumb = l.lookupFunction<Int32 Function(Pointer<Void>, Uint32, Uint32, Pointer<Uint8>), _Thumb>('imonder_render_thumbnail');
    _setOrtho = l.lookupFunction<Void Function(Pointer<Void>, Int32), _Flag>('imonder_set_ortho');
    _setCapture = l.lookupFunction<Void Function(Pointer<Void>, Int32, Int32, Int32), _Capture>('imonder_set_capture');
    _applyPreset = l.lookupFunction<Int32 Function(Pointer<Void>, Int32, Float, Float, Float, Float, Float), _Preset>(
        'imonder_apply_preset');
    _frameAll = l.lookupFunction<Void Function(Pointer<Void>, Float, Float, Float, Float, Float), _FrameAll>('imonder_frame_all');
    _renderExport = l.lookupFunction<
        Int32 Function(Pointer<Void>, Uint32, Uint32, Float, Float, Float, Float, Float, Float, Int32, Pointer<Uint8>),
        _Export>('imonder_render_export');
    _setSnap = l.lookupFunction<Void Function(Pointer<Void>, Int32), _Flag>('imonder_set_snap');
    _visibleBytes = l.lookupFunction<Pointer<Uint8> Function(Pointer<Void>, Pointer<Uint32>), _Bytes>('imonder_visible_bytes');
    _insert = l.lookupFunction<Int32 Function(Pointer<Void>, Pointer<Uint8>, Uint32), _Load>('imonder_insert');
    _toggleObject = l.lookupFunction<Int32 Function(Pointer<Void>, Int32), _Op>('imonder_toggle_object');
    _selectAllObjects = l.lookupFunction<Void Function(Pointer<Void>), _Void>('imonder_select_all_objects');
    _groupObjects = l.lookupFunction<Int32 Function(Pointer<Void>, Int32), _Op>('imonder_group_objects');
    _exportModel = l.lookupFunction<Pointer<Uint8> Function(Pointer<Void>, Int32, Int32, Pointer<Uint32>), _Export2>('imonder_export');
    _modifiersJson = l.lookupFunction<Pointer<Uint8> Function(Pointer<Void>, Pointer<Uint32>), _Bytes>('imonder_modifiers_json');
    _modifierAdd = l.lookupFunction<Int32 Function(Pointer<Void>, Int32), _Op>('imonder_modifier_add');
    _modifierSet = l.lookupFunction<Int32 Function(Pointer<Void>, Int32, Int32, Float), _ModSet>('imonder_modifier_set');
    _modifierFinish = l.lookupFunction<Int32 Function(Pointer<Void>, Int32, Int32), _ModFinish>('imonder_modifier_finish');
    _setLocalAxes = l.lookupFunction<Void Function(Pointer<Void>, Int32), _Flag>('imonder_set_local_axes');
    _viewsJson = l.lookupFunction<Pointer<Uint8> Function(Pointer<Void>, Pointer<Uint32>), _Bytes>('imonder_views_json');
    _viewSave = l.lookupFunction<Int32 Function(Pointer<Void>, Pointer<Uint8>, Uint32, Float, Int32), _ViewSave>('imonder_view_save');
    _viewApply = l.lookupFunction<Float Function(Pointer<Void>, Int32), _ViewApply>('imonder_view_apply');
    _viewDelete = l.lookupFunction<Int32 Function(Pointer<Void>, Int32), _Op>('imonder_view_delete');
    _viewRename = l.lookupFunction<Int32 Function(Pointer<Void>, Int32, Pointer<Uint8>, Uint32), _ViewRename>('imonder_view_rename');
    _addCharacter = l.lookupFunction<Int32 Function(Pointer<Void>, Pointer<Uint8>, Uint32), _AddCharacter>('imonder_add_character');
    _poseReset = l.lookupFunction<Int32 Function(Pointer<Void>, Int32), _Op>('imonder_pose_reset');
    _poseJson = l.lookupFunction<Pointer<Uint8> Function(Pointer<Void>, Pointer<Uint32>), _Bytes>('imonder_pose_json');
    _setMannequin = l.lookupFunction<Void Function(Pointer<Void>, Int32), _Flag>('imonder_set_mannequin');
    _render = l.lookupFunction<
        Int32 Function(Pointer<Void>, Uint32, Uint32, Float, Pointer<Uint8>),
        _Render>('imonder_render');
    _handle = l.lookupFunction<_Create, _Create>('imonder_create')();
  }

  late final Pointer<Void> _handle;
  late final _Destroy _destroy;
  late final _Vec2 _orbit;
  late final _Vec2 _pan;
  late final _Vec1 _zoom;
  late final _Int1 _snap;
  late final _Int1 _snapAxis;
  late final _Angles _angles;
  late final _Flag _setEditMode;
  late final _Flag _setSelectMode;
  late final _Flag _setTool;
  late final _Void _selectAll;
  late final _Op _opBegin;
  late final _OpAdjust _opAdjust;
  late final _OpRange _opRange;
  late final _Void _opCommit;
  late final _Tap _tap;
  late final _Pt _dragBegin;
  late final _Vec2 _dragUpdate;
  late final _Destroy _dragEnd;
  late final _Query _undo;
  late final _Query _redo;
  late final _Query _status;
  late final _Op _addObject;
  late final _Query _duplicateObject;
  late final _Query _deleteObject;
  late final _Op _selectObject;
  late final _SetVisible _setVisible;
  late final _Bytes _sceneJson;
  late final _Bytes _save;
  late final _FreeBytes _freeBytes;
  late final _Load _load;
  late final _Void _newWork;
  late final _Revision _revision;
  late final _Thumb _thumb;
  late final _Flag _setOrtho;
  late final _Capture _setCapture;
  late final _Preset _applyPreset;
  late final _FrameAll _frameAll;
  late final _Export _renderExport;
  late final _Flag _setSnap;
  late final _Bytes _visibleBytes;
  late final _Load _insert;
  late final _Op _toggleObject;
  late final _Void _selectAllObjects;
  late final _Op _groupObjects;
  late final _Export2 _exportModel;
  late final _Bytes _modifiersJson;
  late final _Op _modifierAdd;
  late final _ModSet _modifierSet;
  late final _ModFinish _modifierFinish;
  late final _Flag _setLocalAxes;
  late final _Bytes _viewsJson;
  late final _ViewSave _viewSave;
  late final _ViewApply _viewApply;
  late final _Op _viewDelete;
  late final _ViewRename _viewRename;
  late final _Render _render;
  late final _AddCharacter _addCharacter;
  late final _Op _poseReset;
  late final _Bytes _poseJson;
  late final _Flag _setMannequin;

  Pointer<Uint8>? _buf;
  int _bufLen = 0;
  bool _disposed = false;

  /// Rotates the view; deltas are in radians.
  void orbit(double dx, double dy) => _orbit(_handle, dx, dy);

  /// Pans the view; deltas are fractions of the viewport height.
  void pan(double dx, double dy) => _pan(_handle, dx, dy);

  /// `factor` > 1 zooms in.
  void zoom(double factor) => _zoom(_handle, factor);

  /// 0 front, 1 right, 2 top, 3 perspective.
  void snapView(int preset) => _snap(_handle, preset);

  /// Looks along a world axis: 0 +X, 1 -X, 2 +Y, 3 -Y, 4 +Z, 5 -Z.
  void snapAxis(int axis) => _snapAxis(_handle, axis);

  /// Camera (yaw, pitch) in radians.
  (double, double) angles() {
    final p = malloc<Float>(2);
    try {
      _angles(_handle, p);
      return (p[0], p[1]);
    } finally {
      malloc.free(p);
    }
  }

  void setEditMode(bool on) => _setEditMode(_handle, on ? 1 : 0);

  /// 0 vertex, 1 edge, 2 face.
  void setSelectMode(int mode) => _setSelectMode(_handle, mode);

  /// 0 move, 1 rotate, 2 scale, 3 loop cut, anything else: none.
  void setTool(int tool) => _setTool(_handle, tool);

  void selectAll() => _selectAll(_handle);

  /// Runs an operation on the selection: 0 extrude, 1 inset, 2 loop cut, 3 bevel, 4 merge, 5 delete.
  /// False if it does not apply to the current selection.
  bool opBegin(int kind) => _opBegin(_handle, kind) == 1;

  /// Sets the value of the active operation (recomputes it from its base).
  bool opAdjust(double value) => _opAdjust(_handle, value) == 1;

  /// (min, max, current, isInteger) of the active operation, or null.
  (double, double, double, bool)? opRange() {
    final p = malloc<Float>(4);
    try {
      if (_opRange(_handle, p) != 1) return null;
      return (p[0], p[1], p[2], p[3] != 0);
    } finally {
      malloc.free(p);
    }
  }

  void opCommit() => _opCommit(_handle);

  /// Tap-select; `nx`/`ny` are fractions of the viewport. True if an element was hit.
  bool tap(double nx, double ny, {bool add = false}) => _tap(_handle, nx, ny, add ? 1 : 0) == 1;

  /// True if a move handle was grabbed.
  bool dragBegin(double nx, double ny) => _dragBegin(_handle, nx, ny) == 1;
  void dragUpdate(double dnx, double dny) => _dragUpdate(_handle, dnx, dny);
  void dragEnd() => _dragEnd(_handle);

  bool undo() => _undo(_handle) == 1;
  bool redo() => _redo(_handle) == 1;

  /// Bit 0 can undo, 1 can redo, 2 has selection, 3 adjustable operation active, 4-5 select mode.
  int status() => _status(_handle);

  // ------------------------------------------------------------------ objects --

  /// 0 cube, 1 plane, 2 cylinder, 3 cone, 4 sphere, 5 torus.
  bool addObject(int kind) => _addObject(_handle, kind) == 1;
  bool duplicateObject() => _duplicateObject(_handle) == 1;
  bool deleteObject() => _deleteObject(_handle) == 1;
  bool selectObject(int index) => _selectObject(_handle, index) == 1;
  /// Adds the object (and its group) to the selection, or takes it out.
  bool toggleObject(int index) => _toggleObject(_handle, index) == 1;
  void selectAllObjects() => _selectAllObjects(_handle);

  /// Groups (true) or ungroups (false) the selected objects; false if nothing changed.
  bool groupObjects(bool on) => _groupObjects(_handle, on ? 1 : 0) == 1;

  bool setVisible(int index, bool visible) => _setVisible(_handle, index, visible ? 1 : 0) == 1;

  Uint8List _takeBytes(Pointer<Uint8> p, Pointer<Uint32> len) {
    final n = len.value;
    final out = Uint8List.fromList(p.asTypedList(n));
    _freeBytes(p, n);
    return out;
  }

  List<SceneObject> objects() {
    final len = malloc<Uint32>();
    try {
      final bytes = _takeBytes(_sceneJson(_handle, len), len);
      final list = jsonDecode(utf8.decode(bytes)) as List<dynamic>;
      return [
        for (final o in list)
          SceneObject(o['name'] as String, o['visible'] as bool, o['active'] as bool,
              selected: o['selected'] as bool, group: o['group'] as int),
      ];
    } finally {
      malloc.free(len);
    }
  }

  // --------------------------------------------------------------------- files --

  /// The work in the `.imnd` format.
  Uint8List save() {
    final len = malloc<Uint32>();
    try {
      return _takeBytes(_save(_handle, len), len);
    } finally {
      malloc.free(len);
    }
  }

  /// Transform along the active object's own axes (true) or the world's.
  void setLocalAxes(bool on) => _setLocalAxes(_handle, on ? 1 : 0);

  // -------------------------------------------------------------------- views --

  List<SavedViewInfo> views() {
    final len = malloc<Uint32>();
    try {
      final list = jsonDecode(utf8.decode(_takeBytes(_viewsJson(_handle, len), len))) as List<dynamic>;
      return [
        for (final v in list) SavedViewInfo(v['name'] as String, v['ortho'] as bool, (v['aspect'] as num).toDouble()),
      ];
    } finally {
      malloc.free(len);
    }
  }

  /// Saves the camera as [name]; with [replace] an existing view of that name is overwritten.
  int viewSave(String name, {double aspect = 0, bool replace = false}) {
    final bytes = Uint8List.fromList(utf8.encode(name));
    var i = -1;
    _withBytes(bytes, (p) {
      i = _viewSave(_handle, p, bytes.length, aspect, replace ? 1 : 0);
      return true;
    });
    return i;
  }

  /// Moves the camera to a saved view; the frame aspect it was saved with (0 if none), or null.
  double? viewApply(int index) {
    final a = _viewApply(_handle, index);
    return a < 0 ? null : a;
  }

  bool viewDelete(int index) => _viewDelete(_handle, index) == 1;

  bool viewRename(int index, String name) {
    final bytes = Uint8List.fromList(utf8.encode(name));
    return _withBytes(bytes, (p) => _viewRename(_handle, index, p, bytes.length) == 1);
  }

  // --------------------------------------------------------------- characters --

  /// Adds a registered character standing where the camera looks; false if [id] is unknown.
  bool addCharacter(String id) {
    final bytes = Uint8List.fromList(utf8.encode(id));
    return _withBytes(bytes, (p) => _addCharacter(_handle, p, bytes.length) == 1);
  }

  /// Pose mode: back to the rest pose, for the selected bone or (with [all]) every bone.
  bool poseReset({bool all = false}) => _poseReset(_handle, all ? 1 : 0) == 1;

  /// Pose mode: the selected bone's name (Japanese), or null.
  String? poseBone() {
    final len = malloc<Uint32>();
    try {
      final j = jsonDecode(utf8.decode(_takeBytes(_poseJson(_handle, len), len))) as Map<String, dynamic>;
      return j['bone'] as String?;
    } finally {
      malloc.free(len);
    }
  }

  /// Characters as plain grey figures (true) or textured.
  void setMannequin(bool on) => _setMannequin(_handle, on ? 1 : 0);

  // ---------------------------------------------------------------- modifiers --

  List<ModifierInfo> modifiers() {
    final len = malloc<Uint32>();
    try {
      final list = jsonDecode(utf8.decode(_takeBytes(_modifiersJson(_handle, len), len))) as List<dynamic>;
      return [for (final m in list) ModifierInfo.fromJson(m as Map<String, dynamic>)];
    } finally {
      malloc.free(len);
    }
  }

  /// Adds a modifier to the active object (0 mirror, 1 array); its index, or -1.
  int modifierAdd(int kind) => _modifierAdd(_handle, kind);

  /// Mirror params: 0 enabled, 1-3 X/Y/Z, 4 merge. Array: 0 enabled, 1 count, 2 spacing, 3 axis, 4 merge.
  bool modifierSet(int index, int param, double value) => _modifierSet(_handle, index, param, value) == 1;

  /// Applies (bakes, together with the ones above it) or removes a modifier.
  bool modifierFinish(int index, {required bool apply}) => _modifierFinish(_handle, index, apply ? 1 : 0) == 1;

  /// The visible objects (or only the selected ones) as glTF binary ([obj] false) or OBJ text.
  Uint8List exportModel({required bool obj, bool selectedOnly = false}) {
    final len = malloc<Uint32>();
    try {
      return _takeBytes(_exportModel(_handle, obj ? 1 : 0, selectedOnly ? 1 : 0, len), len);
    } finally {
      malloc.free(len);
    }
  }

  /// Snap transforms to other objects' surfaces, the grid, 15° and 0.1x steps.
  void setSnap(bool on) => _setSnap(_handle, on ? 1 : 0);

  /// The visible objects as a work file (for saving a preset).
  Uint8List visibleBytes() {
    final len = malloc<Uint32>();
    try {
      return _takeBytes(_visibleBytes(_handle, len), len);
    } finally {
      malloc.free(len);
    }
  }

  /// Adds a preset's objects to the work; false if the data is not a valid work.
  bool insert(Uint8List data) => _withBytes(data, (p) => _insert(_handle, p, data.length) == 1);

  bool _withBytes(Uint8List data, bool Function(Pointer<Uint8>) f) {
    final p = malloc<Uint8>(data.isEmpty ? 1 : data.length);
    try {
      p.asTypedList(data.length).setAll(0, data);
      return f(p);
    } finally {
      malloc.free(p);
    }
  }

  /// Replaces the work; false (and nothing changes) if the data is not a valid work.
  bool load(Uint8List data) {
    final p = malloc<Uint8>(data.isEmpty ? 1 : data.length);
    try {
      p.asTypedList(data.length).setAll(0, data);
      return _load(_handle, p, data.length) == 1;
    } finally {
      malloc.free(p);
    }
  }

  void newWork() => _newWork(_handle);

  /// Changes whenever the work changes (not for camera moves).
  int revision() => _revision(_handle);

  /// RGBA thumbnail of the whole work from a fixed viewpoint.
  Uint8List? thumbnail(int w, int h) {
    final p = malloc<Uint8>(w * h * 4);
    try {
      return _thumb(_handle, w, h, p) == 1 ? Uint8List.fromList(p.asTypedList(w * h * 4)) : null;
    } finally {
      malloc.free(p);
    }
  }

  // ------------------------------------------------------------------ capture --

  void setOrtho(bool on) => _setOrtho(_handle, on ? 1 : 0);

  /// Enter / leave capture mode. While on, the view shows exactly what an image will show.
  void setCapture(bool on, {bool grid = true, bool edges = true}) =>
      _setCapture(_handle, on ? 1 : 0, grid ? 1 : 0, edges ? 1 : 0);

  /// Preset direction (0 diorama, 1 three-quarter, 2 front, 3 top, 4 side), framed so everything
  /// fits inside [rect] (fractions of a view whose width/height is [viewAspect]).
  bool applyPreset(int preset, double viewAspect, (double, double, double, double) rect) =>
      _applyPreset(_handle, preset, viewAspect, rect.$1, rect.$2, rect.$3, rect.$4) == 1;

  /// Zooms and centres (same direction) so everything fits inside [rect].
  void frameAll(double viewAspect, (double, double, double, double) rect) =>
      _frameAll(_handle, viewAspect, rect.$1, rect.$2, rect.$3, rect.$4);

  /// RGBA image of what [rect] shows, at [w] x [h].
  Uint8List? renderExport(int w, int h, double scale, double viewAspect, (double, double, double, double) rect,
      {bool transparent = false}) {
    final p = malloc<Uint8>(w * h * 4);
    try {
      final ok = _renderExport(_handle, w, h, scale, viewAspect, rect.$1, rect.$2, rect.$3, rect.$4, transparent ? 1 : 0, p);
      return ok == 1 ? Uint8List.fromList(p.asTypedList(w * h * 4)) : null;
    } finally {
      malloc.free(p);
    }
  }

  /// Renders an RGBA8 frame. The returned bytes are a fresh copy.
  Uint8List? render(int w, int h, double scale) {
    if (_disposed || w <= 0 || h <= 0) return null;
    final need = w * h * 4;
    if (_bufLen < need) {
      if (_buf != null) malloc.free(_buf!);
      _buf = malloc<Uint8>(need);
      _bufLen = need;
    }
    if (_render(_handle, w, h, scale, _buf!) != 1) return null;
    return Uint8List.fromList(_buf!.asTypedList(need));
  }

  void dispose() {
    if (_disposed) return;
    _disposed = true;
    _destroy(_handle);
    if (_buf != null) malloc.free(_buf!);
    _buf = null;
  }
}
