import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:imonder/core/native_core.dart' as core;
import 'package:imonder/storage/work_store.dart';
import 'package:imonder/ui/editor_screen.dart';
import 'package:imonder/ui/gallery_screen.dart';

/// Real file IO finishes outside the fake-async zone of widget tests, and every `await` in a
/// chain needs another pump before it continues, so alternate real waiting and pumping.
Future<void> settle(WidgetTester tester, {int rounds = 120}) async {
  for (var i = 0; i < rounds; i++) {
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 10)));
    await tester.pump(const Duration(milliseconds: 10));
  }
}

/// Taps a toolbar button, scrolling the toolbar first if the button is off screen.
Future<void> tapTool(WidgetTester tester, String tooltip) async {
  await tester.ensureVisible(find.byTooltip(tooltip));
  await tester.pumpAndSettle();
  await tester.tap(find.byTooltip(tooltip));
}

/// Runs the real UI against the real Rust library. Needs `cargo build --release` in rust/ first.
void main() {
  final lib = File('rust/target/release/libimonder_core.so');
  final skip = !lib.existsSync();
  late Directory docs;

  setUp(() {
    core.debugLibraryPath = lib.absolute.path;
    docs = Directory.systemTemp.createTempSync('imonder_app_');
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(
      const MethodChannel('plugins.flutter.io/path_provider'),
      (call) async => docs.path,
    );
  });

  tearDown(() {
    core.debugLibraryPath = null;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(const MethodChannel('plugins.flutter.io/path_provider'), null);
    docs.deleteSync(recursive: true);
  });

  testWidgets('the editor starts a work, saves it and offers object tools', (tester) async {
    tester.view.physicalSize = const Size(780, 1688);
    tester.view.devicePixelRatio = 2.0;
    addTearDown(tester.view.reset);

    await tester.pumpWidget(const MaterialApp(home: EditorScreen()));
    await settle(tester);
    final works = Directory('${docs.path}/works');
    expect(works.existsSync(), isTrue);
    expect(works.listSync().where((e) => e.path.endsWith('.imnd')), hasLength(1));
    expect(works.listSync().where((e) => e.path.endsWith('.png')), hasLength(1), reason: 'thumbnail written');

    expect(find.byTooltip('追加'), findsOneWidget);
    expect(find.byTooltip('ギャラリー'), findsOneWidget);
    await tester.tap(find.byTooltip('追加'));
    await tester.pumpAndSettle();
    expect(find.text('トーラス'), findsOneWidget);
    await tester.tap(find.text('球'));
    await tester.pumpAndSettle();

    // Objects are listed in the scene sheet.
    await tester.tap(find.byTooltip('シーン'));
    await tester.pumpAndSettle();
    expect(find.text('立方体'), findsOneWidget);
    expect(find.text('球'), findsOneWidget);

    // Close the scene sheet, leave the editor (saves on the way out) and start the app again.
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    await tester.pumpWidget(const SizedBox()); // dispose: cancels the autosave timer
    await settle(tester, rounds: 40);

    await tester.pumpWidget(const MaterialApp(home: EditorScreen()));
    await settle(tester);
    await tester.tap(find.byTooltip('シーン'));
    await tester.pumpAndSettle();
    expect(find.text('立方体'), findsOneWidget, reason: 'the work came back after a restart');
    expect(find.text('球'), findsOneWidget);
    expect(works.listSync().where((e) => e.path.endsWith('.imnd')), hasLength(1), reason: 'reopened, not duplicated');

    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    await tester.pumpWidget(const SizedBox());
    await settle(tester, rounds: 30);
  }, skip: skip);

  testWidgets('capture: diorama preset, square 2K PNG saved, back to editing', (tester) async {
    tester.view.physicalSize = const Size(780, 1688);
    tester.view.devicePixelRatio = 2.0;
    addTearDown(tester.view.reset);
    final saved = <(Uint8List, String)>[];

    await tester.pumpWidget(MaterialApp(
      home: EditorScreen(saveCapture: (png, name) async => saved.add((png, name))),
    ));
    await settle(tester);
    await tester.tap(find.byTooltip('撮影'));
    await settle(tester, rounds: 20);
    expect(find.text('箱庭'), findsOneWidget);
    expect(find.byTooltip('ギャラリー'), findsNothing, reason: 'editing UI is hidden while capturing');
    await tester.tap(find.text('箱庭'));
    await settle(tester, rounds: 20);
    await tester.tap(find.text('保存 2K'));
    await settle(tester, rounds: 200);
    expect(saved, hasLength(1));
    final (png, name) = saved.single;
    expect(name, startsWith('imonder_'));
    expect(png.sublist(1, 4), 'PNG'.codeUnits);
    final data = ByteData.sublistView(png);
    expect((data.getUint32(16), data.getUint32(20)), (2048, 2048), reason: 'square, 2K');
    expect(find.textContaining('写真に保存しました'), findsOneWidget);

    await tester.tap(find.byTooltip('撮影をやめる'));
    await settle(tester, rounds: 20);
    expect(find.byTooltip('ギャラリー'), findsOneWidget);
    expect(find.text('透視'), findsOneWidget, reason: 'the editing view is perspective again');

    await tester.pumpWidget(const SizedBox());
    await settle(tester, rounds: 30);
  }, skip: skip);

  testWidgets('presets: save visible objects, insert them, start a new work from one; snap toggle', (tester) async {
    tester.view.physicalSize = const Size(780, 1688);
    tester.view.devicePixelRatio = 2.0;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(const MaterialApp(home: EditorScreen()));
    await settle(tester);

    Future<List<String>> sceneNames() async {
      await tester.tap(find.byTooltip('シーン'));
      await tester.pumpAndSettle();
      final names = tester
          .widgetList<ListTile>(find.byType(ListTile))
          .map((t) => (t.title as Text).data!)
          .toList();
      await tester.tapAt(const Offset(10, 10));
      await tester.pumpAndSettle();
      return names;
    }

    // Snap toggle.
    expect(find.byTooltip('スナップ：オフ'), findsOneWidget);
    await tester.tap(find.byTooltip('スナップ：オフ'));
    await tester.pump();
    expect(find.byTooltip('スナップ：オン'), findsOneWidget);

    // Cube + sphere, saved as a preset.
    await tester.tap(find.byTooltip('追加'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('球'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('シーン'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('プリセットに登録'));
    await settle(tester, rounds: 20);
    await tester.enterText(find.byType(TextField), 'へや');
    await tester.tap(find.text('登録'));
    await settle(tester, rounds: 60);
    expect(find.textContaining('「へや」をプリセットに登録しました'), findsOneWidget);

    // Inserted from the add menu: the objects come in next to the existing ones.
    await tester.tap(find.byTooltip('追加'));
    await settle(tester, rounds: 30);
    expect(find.text('へや'), findsOneWidget);
    await tester.tap(find.text('へや'));
    await settle(tester, rounds: 30);
    expect(await sceneNames(), ['立方体', '球', '立方体.001', '球.001']);

    // A new work started from the preset holds exactly its objects.
    await tester.tap(find.byTooltip('ギャラリー'));
    await settle(tester, rounds: 40);
    await tester.tap(find.text('新規'));
    await settle(tester, rounds: 30);
    expect(find.text('空の作品（立方体ひとつ）'), findsOneWidget);
    await tester.tap(find.text('へや'));
    await settle(tester, rounds: 60);
    expect(await sceneNames(), ['立方体', '球']);

    await tester.pumpWidget(const SizedBox());
    await settle(tester, rounds: 30);
  }, skip: skip);

  testWidgets('multi-select from the toolbar, grouping shown in the scene list', (tester) async {
    tester.view.physicalSize = const Size(780, 1688);
    tester.view.devicePixelRatio = 2.0;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(const MaterialApp(home: EditorScreen()));
    await settle(tester);
    await tester.tap(find.byTooltip('追加'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('球'));
    await settle(tester, rounds: 10);

    await tapTool(tester, 'グループ化');
    await settle(tester, rounds: 10);
    expect(find.textContaining('2つ以上のオブジェクトを選んでください'), findsOneWidget);
    await tapTool(tester, '全選択');
    await settle(tester, rounds: 10);
    await tapTool(tester, 'グループ化');
    await settle(tester, rounds: 10);
    expect(find.byTooltip('グループ解除'), findsOneWidget);

    await tester.tap(find.byTooltip('シーン'));
    await tester.pumpAndSettle();
    expect(find.text('グループ 1'), findsNWidgets(2));
    expect(tester.widgetList<Checkbox>(find.byType(Checkbox)).every((c) => c.value == true), isTrue);
    // Unticking one member takes the whole group out of the selection.
    await tester.tap(find.byType(Checkbox).first);
    await tester.pumpAndSettle();
    expect(tester.widgetList<Checkbox>(find.byType(Checkbox)).every((c) => c.value == false), isTrue);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();

    // The add-select toggle lights up.
    await tapTool(tester, '追加選択');
    await settle(tester, rounds: 10);
    final button = tester.widget<IconButton>(find.ancestor(of: find.byIcon(Icons.library_add_check_outlined), matching: find.byType(IconButton)));
    expect(button.style, isNotNull, reason: 'highlighted while on');

    await tester.pumpWidget(const SizedBox());
    await settle(tester, rounds: 30);
  }, skip: skip);

  testWidgets('export: glTF by default, OBJ of the selection, named after the work', (tester) async {
    tester.view.physicalSize = const Size(780, 1688);
    tester.view.devicePixelRatio = 2.0;
    addTearDown(tester.view.reset);
    final saved = <(String, Uint8List)>[];
    await tester.pumpWidget(MaterialApp(
      home: EditorScreen(saveExport: (name, bytes) async {
        saved.add((name, bytes));
        return '/somewhere/$name';
      }),
    ));
    await settle(tester);
    await tester.tap(find.byTooltip('追加'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('トーラス'));
    await settle(tester, rounds: 10);

    Future<void> openExport() async {
      await tester.tap(find.byTooltip('シーン'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('書き出し（glTF / OBJ）'));
      await settle(tester, rounds: 30);
    }

    await openExport();
    await tester.tap(find.text('保存先を選んで書き出す'));
    await settle(tester, rounds: 30);
    expect(saved.last.$1, '無題.glb');
    expect(String.fromCharCodes(saved.last.$2.sublist(0, 4)), 'glTF');
    expect(find.textContaining('「無題.glb」を書き出しました'), findsOneWidget);

    await openExport();
    await tester.tap(find.text('OBJ (.obj)'));
    await tester.tap(find.text('選択中だけ'));
    await tester.pump();
    await tester.tap(find.text('保存先を選んで書き出す'));
    await settle(tester, rounds: 30);
    expect(saved.last.$1, '無題.obj');
    final text = utf8.decode(saved.last.$2);
    expect(text, contains('o トーラス'));
    expect(text, isNot(contains('o 立方体')), reason: 'only the selected torus');

    await tester.pumpWidget(const SizedBox());
    await settle(tester, rounds: 30);
  }, skip: skip);

  testWidgets('modifier sheet: add an array, change it, apply it', (tester) async {
    tester.view.physicalSize = const Size(780, 1688);
    tester.view.devicePixelRatio = 2.0;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(const MaterialApp(home: EditorScreen()));
    await settle(tester);
    await tapTool(tester, 'モディファイア');
    await tester.pumpAndSettle();
    expect(find.textContaining('「＋」でミラーか配列を追加します'), findsOneWidget);
    await tester.tap(find.byTooltip('モディファイアを追加'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('配列'));
    await tester.pumpAndSettle();
    expect(find.text('3'), findsOneWidget, reason: 'three copies by default');
    await tester.tap(find.byTooltip('増やす'));
    await tester.pump();
    expect(find.text('4'), findsOneWidget);
    await tester.tap(find.text('Z').last);
    await tester.pump();
    await tester.tap(find.byTooltip('適用（形に焼き込む）'));
    await tester.pump();
    expect(find.textContaining('「＋」でミラーか配列を追加します'), findsOneWidget, reason: 'baked: the stack is empty again');
    await tester.tapAt(const Offset(10, 300));
    await tester.pumpAndSettle();
    // Undo brings the modifier back (applying is one undo step).
    await tester.tap(find.byTooltip('元に戻す'));
    await tester.pump();
    await tapTool(tester, 'モディファイア');
    await tester.pumpAndSettle();
    expect(find.text('4'), findsOneWidget);

    await tester.pumpWidget(const SizedBox());
    await settle(tester, rounds: 30);
  }, skip: skip);

  testWidgets('characters: add NETAI, pose mode tools, display toggle, kept when reopened', (tester) async {
    tester.view.physicalSize = const Size(780, 1688);
    tester.view.devicePixelRatio = 2.0;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(const MaterialApp(home: EditorScreen()));
    await settle(tester);
    await tapTool(tester, '追加');
    await tester.pumpAndSettle();
    expect(find.text('キャラクター（ポーズ人形）'), findsOneWidget);
    await tester.tap(find.text('NETAI'));
    await tester.pumpAndSettle();
    expect(find.textContaining('「NETAI」を置きました'), findsOneWidget);
    await tester.tap(find.byTooltip('オブジェクトモード（タップでポーズモード）'));
    await tester.pumpAndSettle();
    expect(find.byTooltip('ポーズモード'), findsOneWidget);
    expect(find.text('体をタップして骨を選択'), findsOneWidget);
    expect(find.byTooltip('押し出し'), findsNothing, reason: 'mesh tools are hidden while posing');
    await tapTool(tester, 'この骨を戻す');
    await tester.pumpAndSettle();
    expect(find.text('骨をタップして選んでください'), findsOneWidget);
    await tapTool(tester, 'ポーズを全部戻す');
    await tester.pumpAndSettle();
    expect(find.text('もう元のポーズです'), findsOneWidget);
    await tapTool(tester, '表示切替（テクスチャ／人形）');
    await tester.pumpAndSettle();
    expect(find.text('人形表示（灰色）にしました'), findsOneWidget);
    await tester.tap(find.byTooltip('ポーズモード'));
    await tester.pumpAndSettle();
    expect(find.byTooltip('オブジェクトモード（タップでポーズモード）'), findsOneWidget);

    // The work is saved with the character and opens again.
    await tester.pumpWidget(const SizedBox());
    await settle(tester, rounds: 30);
    await tester.pumpWidget(const MaterialApp(home: EditorScreen()));
    await settle(tester);
    expect(find.byTooltip('オブジェクトモード（タップでポーズモード）'), findsOneWidget, reason: 'the character is still active');

    await tester.pumpWidget(const SizedBox());
    await settle(tester, rounds: 30);
  }, skip: skip);

  testWidgets('shoot again from the last shot: the same picture, byte for byte', (tester) async {
    tester.view.physicalSize = const Size(780, 1688);
    tester.view.devicePixelRatio = 2.0;
    addTearDown(tester.view.reset);
    final saved = <Uint8List>[];
    await tester.pumpWidget(MaterialApp(
      home: EditorScreen(saveCapture: (png, name) async => saved.add(png)),
    ));
    await settle(tester);
    await tester.tap(find.byTooltip('撮影'));
    await settle(tester, rounds: 20);
    await tester.tap(find.text('箱庭'));
    await settle(tester, rounds: 10);
    await tester.tap(find.text('4:5'));
    await settle(tester, rounds: 10);
    await tester.tap(find.text('保存 2K'));
    await settle(tester, rounds: 200);
    expect(saved, hasLength(1));

    // Wander off: another preset and another frame shape.
    final presetRow = find.descendant(of: find.byKey(const Key('capture-presets')), matching: find.byType(Scrollable)).first;
    await tester.scrollUntilVisible(find.text('真上'), 80, scrollable: presetRow);
    await tester.pumpAndSettle(); // let the fling stop, or the tap only stops the scroll
    await tester.tap(find.text('真上'));
    await tester.tap(find.text('16:9'));
    await settle(tester, rounds: 10);
    // Back to where the first picture was taken.
    await tester.scrollUntilVisible(find.text('前回の撮影'), -80, scrollable: presetRow);
    await tester.pumpAndSettle();
    await tester.tap(find.text('前回の撮影'));
    await settle(tester, rounds: 10);
    expect(tester.widget<ChoiceChip>(find.widgetWithText(ChoiceChip, '4:5')).selected, isTrue, reason: 'frame shape restored');
    await tester.tap(find.text('保存 2K'));
    await settle(tester, rounds: 200);
    expect(saved, hasLength(2));
    expect(saved[1], saved[0], reason: 'same position and frame give the same image');

    // The editor's view list shows it too, and the axes toggle switches.
    await tester.tap(find.byTooltip('撮影をやめる'));
    await settle(tester, rounds: 10);
    await tester.tap(find.byTooltip('視点'));
    await tester.pumpAndSettle();
    expect(find.text('前回の撮影'), findsOneWidget);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    expect(find.text('ワールド'), findsOneWidget);
    await tester.tap(find.text('ワールド'));
    await tester.pump();
    expect(find.text('ローカル'), findsOneWidget);

    await tester.pumpWidget(const SizedBox());
    await settle(tester, rounds: 30);
  }, skip: skip);

  testWidgets('the gallery lists works and reports what was chosen', (tester) async {
    final store = WorkStore(Directory('${docs.path}/w')..createSync());
    final a = await tester.runAsync(() => store.create(name: 'ねこ'));
    await tester.runAsync(() => store.create(name: 'いぬ'));
    GalleryChoice? choice;
    await tester.pumpWidget(MaterialApp(
      home: Builder(
        builder: (context) => TextButton(
          onPressed: () async => choice = await Navigator.of(context)
              .push<GalleryChoice>(MaterialPageRoute(builder: (_) => GalleryScreen(store: store, currentId: a))),
          child: const Text('open'),
        ),
      ),
    ));
    await tester.tap(find.text('open'));
    await settle(tester, rounds: 30);
    expect(find.text('ねこ'), findsOneWidget);
    expect(find.text('いぬ'), findsOneWidget);
    expect(find.byTooltip('アップデート'), findsOneWidget, reason: 'updates live on the home screen');
    await tester.tap(find.text('ねこ'));
    await tester.pumpAndSettle();
    expect(choice, isA<OpenWork>());
    expect((choice as OpenWork).id, a);

    choice = null;
    await tester.tap(find.text('open'));
    await settle(tester, rounds: 30);
    await tester.tap(find.text('新規'));
    await tester.pumpAndSettle();
    expect(choice, isA<NewWork>());
  });
}
