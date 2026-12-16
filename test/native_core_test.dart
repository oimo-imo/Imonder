import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:imonder/core/native_core.dart';

/// Needs `cargo build --release` in rust/ first; skipped otherwise.
void main() {
  final path = 'rust/target/release/libimonder_core.so';
  final exists = File(path).existsSync();

  test('renders through the FFI boundary', () {
    final core = NativeCore(DynamicLibrary.open(File(path).absolute.path));
    core.orbit(0.2, 0.1);
    core.pan(0.01, 0.0);
    core.zoom(1.1);
    core.snapView(3);
    final px = core.render(160, 120, 1.0)!;
    expect(px.length, 160 * 120 * 4);
    expect(px[3], 255);
    expect(core.render(0, 10, 1.0), isNull);
    core.dispose();
  }, skip: exists ? false : 'rust library not built');

  test('edit mode: tap selects, handle drag moves, undo restores', () {
    final core = NativeCore(DynamicLibrary.open(File(path).absolute.path));
    core.snapView(3);
    core.snapAxis(3); // front
    core.setEditMode(true);
    core.setSelectMode(2);
    core.setTool(0);
    core.render(400, 300, 1.0); // records the aspect ratio
    expect(core.status() & 4, 0);
    expect(core.tap(0.5, 0.5), isTrue);
    expect(core.status() & 4, 4);
    expect(core.tap(0.01, 0.01), isFalse);
    expect(core.status() & 4, 0);
    expect(core.undo(), isFalse);
    core.dispose();
  }, skip: exists ? false : 'rust library not built');

  test('operations: extrude, adjust, range, undo', () {
    final core = NativeCore(DynamicLibrary.open(File(path).absolute.path));
    core.snapAxis(3);
    core.setEditMode(true);
    core.setSelectMode(2);
    core.render(400, 300, 1.0);
    expect(core.opBegin(0), isFalse, reason: 'nothing selected');
    core.tap(0.5, 0.5);
    expect(core.opBegin(0), isTrue);
    expect(core.status() & 8, 8);
    final r = core.opRange()!;
    expect((r.$1, r.$2, r.$3, r.$4), (-2.0, 2.0, 0.5, false));
    expect(core.opAdjust(1.0), isTrue);
    expect(core.opRange()!.$3, 1.0);
    expect(core.undo(), isTrue);
    expect(core.status() & 8, 0);
    expect(core.opRange(), isNull);
    core.setTool(3);
    core.dispose();
  }, skip: exists ? false : 'rust library not built');

  test('objects: add, list, hide, save and load', () {
    final core = NativeCore(DynamicLibrary.open(File(path).absolute.path));
    expect(core.objects().map((o) => o.name), ['立方体']);
    expect(core.addObject(4), isTrue);
    expect(core.addObject(99), isFalse);
    var list = core.objects();
    expect(list.map((o) => o.name), ['立方体', '球']);
    expect(list.last.active, isTrue);
    expect(core.setVisible(0, false), isTrue);
    expect(core.objects().first.visible, isFalse);
    expect(core.selectObject(0), isTrue);
    expect(core.selectObject(7), isFalse);

    final rev = core.revision();
    final bytes = core.save();
    expect(bytes.sublist(0, 4), [0x49, 0x4d, 0x4e, 0x44]); // "IMND"

    final other = NativeCore(DynamicLibrary.open(File(path).absolute.path));
    expect(other.load(bytes), isTrue);
    list = other.objects();
    expect(list.map((o) => o.name), ['立方体', '球']);
    expect(list.first.visible, isFalse);
    expect(other.load(Uint8List.fromList([1, 2, 3])), isFalse);
    expect(other.objects().length, 2, reason: 'a bad file changes nothing');
    other.newWork();
    expect(other.objects().map((o) => o.name), ['立方体']);

    expect(core.revision(), rev);
    expect(core.duplicateObject(), isTrue);
    expect(core.revision(), greaterThan(rev));
    expect(core.deleteObject(), isTrue);

    final thumb = core.thumbnail(64, 64)!;
    expect(thumb.length, 64 * 64 * 4);
    expect(core.thumbnail(0, 64), isNull);
    core.dispose();
    other.dispose();
  }, skip: exists ? false : 'rust library not built');

  test('capture: presets, ortho, cropped export', () {
    final core = NativeCore(DynamicLibrary.open(File(path).absolute.path));
    core.render(300, 600, 1.0);
    core.setCapture(true, grid: false, edges: true);
    expect(core.status() & 512, 512);
    expect(core.applyPreset(0, 0.5, (0.0, 0.25, 1.0, 0.75)), isTrue);
    expect(core.status() & 256, 256, reason: 'diorama is orthographic');
    expect(core.applyPreset(9, 0.5, (0.0, 0.25, 1.0, 0.75)), isFalse);
    core.frameAll(0.5, (0.0, 0.25, 1.0, 0.75));
    final img = core.renderExport(64, 64, 1.0, 0.5, (0.0, 0.25, 1.0, 0.75), transparent: true)!;
    expect(img.length, 64 * 64 * 4);
    expect(img[3], 0, reason: 'transparent corner');
    expect(img[(32 * 64 + 32) * 4 + 3], 255, reason: 'model in the middle');
    expect(core.renderExport(64, 64, 1.0, 0.5, (0.5, 0.5, 0.5, 0.5)), isNull, reason: 'empty rect');
    core.setCapture(false);
    expect(core.status() & 256, 0, reason: 'editing camera restored');
    core.setOrtho(true);
    expect(core.status() & 256, 256);
    core.dispose();
  }, skip: exists ? false : 'rust library not built');

  test('multi-select and groups', () {
    final core = NativeCore(DynamicLibrary.open(File(path).absolute.path));
    core.addObject(4);
    core.addObject(2);
    expect(core.objects().where((o) => o.selected).map((o) => o.name), ['円柱'], reason: 'a new object is the selection');
    expect(core.toggleObject(0), isTrue);
    expect(core.objects().where((o) => o.selected).map((o) => o.name), ['立方体', '円柱']);
    expect(core.status() & 2048, 2048);
    expect(core.groupObjects(true), isTrue);
    expect(core.objects().map((o) => o.group), [1, 0, 1]);
    expect(core.selectObject(1), isTrue);
    expect(core.objects().where((o) => o.selected).map((o) => o.name), ['球']);
    expect(core.selectObject(2), isTrue);
    expect(core.objects().where((o) => o.selected).map((o) => o.name), ['立方体', '円柱'], reason: 'group');
    core.selectAllObjects();
    expect(core.objects().every((o) => o.selected), isTrue);
    expect(core.groupObjects(false), isTrue);
    expect(core.objects().map((o) => o.group), [0, 0, 0]);
    expect(core.duplicateObject(), isTrue);
    expect(core.objects().length, 6);
    expect(core.deleteObject(), isTrue);
    expect(core.objects().length, 3);
    core.dispose();
  }, skip: exists ? false : 'rust library not built');

  test('export: glb and obj', () {
    final core = NativeCore(DynamicLibrary.open(File(path).absolute.path));
    core.addObject(4);
    final glb = core.exportModel(obj: false);
    expect(String.fromCharCodes(glb.sublist(0, 4)), 'glTF');
    final obj = String.fromCharCodes(core.exportModel(obj: true));
    expect(obj, startsWith('# Imonder'));
    final selected = utf8.decode(core.exportModel(obj: true, selectedOnly: true));
    expect(selected, contains('o 球'));
    expect(selected, isNot(contains('o 立方体')));
    core.dispose();
  }, skip: exists ? false : 'rust library not built');

  test('modifiers: add, change, apply, remove', () {
    final core = NativeCore(DynamicLibrary.open(File(path).absolute.path));
    expect(core.modifiers(), isEmpty);
    expect(core.modifierAdd(1), 0);
    expect(core.modifierAdd(0), 1);
    expect(core.modifierAdd(7), -1);
    var m = core.modifiers();
    expect(m.map((x) => x.kind), ['array', 'mirror']);
    expect((m[0].count, m[0].spacing, m[0].axis), (3, 1.0, 0));
    expect(m[1].axes, [true, false, false]);
    expect(core.modifierSet(0, 1, 5), isTrue);
    expect(core.modifierSet(1, 3, 1), isTrue);
    m = core.modifiers();
    expect(m[0].count, 5);
    expect(m[1].axes, [true, false, true]);
    expect(core.modifierFinish(1, apply: false), isTrue);
    expect(core.modifierFinish(0, apply: true), isTrue);
    expect(core.modifiers(), isEmpty);
    final obj = utf8.decode(core.exportModel(obj: true));
    expect(obj.split('\n').where((l) => l.startsWith('f ')).length, 30, reason: 'five cubes baked in');
    core.dispose();
  }, skip: exists ? false : 'rust library not built');

  test('saved views and local axes', () {
    final core = NativeCore(DynamicLibrary.open(File(path).absolute.path));
    expect(core.views(), isEmpty);
    expect(core.viewSave('正面', aspect: 1), 0);
    expect(core.viewSave('前回の撮影', aspect: 0.8, replace: true), 1);
    expect(core.viewSave('前回の撮影', aspect: 0.8, replace: true), 1, reason: 'replaced, not added');
    expect(core.views().map((v) => v.name), ['正面', '前回の撮影']);
    expect(core.viewApply(1), closeTo(0.8, 1e-6));
    expect(core.viewApply(5), isNull);
    expect(core.viewRename(0, 'しょうめん'), isTrue);
    expect(core.viewDelete(1), isTrue);
    expect(core.views().map((v) => v.name), ['しょうめん']);
    core.setLocalAxes(true);
    expect(core.status() & 8192, 8192);
    core.dispose();
  }, skip: exists ? false : 'rust library not built');

  test('characters: register, add, pose tools, mannequin, saved works reopen', () {
    final lib = DynamicLibrary.open(File(path).absolute.path);
    expect(registerCharacter('netai', File('assets/characters/netai.glb').readAsBytesSync(), lib), isTrue);
    expect(registerCharacter('broken', Uint8List.fromList([1, 2, 3]), lib), isFalse);
    final core = NativeCore(lib);
    expect(core.addCharacter('nobody'), isFalse);
    expect(core.addCharacter('netai'), isTrue);
    expect(core.status() & 32768, 32768, reason: 'the active object is a character');
    expect(core.objects().last.name, 'キャラクター');
    core.setEditMode(true);
    expect(core.poseBone(), isNull);
    expect(core.poseReset(), isFalse, reason: 'no bone selected');
    expect(core.poseReset(all: true), isFalse, reason: 'already at rest');
    core.setMannequin(true);
    expect(core.status() & 16384, 16384);
    expect(core.render(160, 240, 1.0), isNotNull);
    final saved = core.save();
    final other = NativeCore(lib);
    expect(other.load(saved), isTrue);
    expect(other.objects().map((o) => o.name), contains('キャラクター'));
    core.dispose();
    other.dispose();
  }, skip: exists ? false : 'rust library not built');
}
