"""Оправа: пересчитать модель и выложить STL в позе для печати.

Открыть sensorio-goggles.FCStd в FreeCAD 1.1, поменять в таблице Params число ruler (ширина линзы линейкой) и запустить этот файл:
Макрос → Макросы → Выполнить. Файлы лягут рядом с моделью.
"""

import math
import os

import FreeCAD as App
import MeshPart

PRINTS = {
    "FitStrip": ("fit-strip-tpu.stl", None),
    "FramePrint": ("frame-tpu.stl", None),
    "CassetteHung": ("cassette-tpu.stl", App.Rotation(App.Vector(1, 0, 0), 90)),
    "CassetteCap": ("cassette-cap-tpu.stl", App.Rotation(App.Vector(0, 1, 0), 90)),
    "FoamTemplate": ("foam-template.stl", None),
}


def alias(doc, name):
    """Число из таблицы размеров."""
    return doc.getObject("Params").get(name).Value


def unrolled(line, radius):
    """Контур, раскатанный с цилиндра радиуса radius на плоскость: фланец гнутый, поролон режут плоским."""
    points = []
    wire = line.Shape.Wires[0]
    for edge in wire.OrderedEdges:
        corners = edge.discretize(Deflection=0.02)
        if edge.Orientation == "Reversed":
            corners.reverse()
        points.extend(corners[:-1])
    flat = [App.Vector(radius * math.asin(p.x / radius), p.z, 0) for p in points]
    return [p for p, q in zip(flat, flat[1:] + flat[:1]) if (p - q).Length > 1e-4]


def put(doc, name, content):
    """Записать число в таблицу размеров."""
    sheet = doc.getObject("Params")
    sheet.set(sheet.getCellFromAlias(name), content)


def stand(doc):
    """Наклон, при котором оправа стоит и на ушах, и на углах брови, и высота её нижней точки.

    Уши от ширины линзы не зависят, а бровь растёт вместе с ней: при другой ширине и наклон другой.
    """
    mesh = MeshPart.meshFromShape(Shape=doc.getObject("Frame").Shape, LinearDeflection=0.1, AngularDeflection=0.3)
    points = [p.Vector for p in mesh.Points]
    ears = [p for p in points if abs(p.x) > 84]
    brow = [p for p in points if 55 < abs(p.x) < 80]
    sunk = alias(doc, "print_cut") - 0.6
    best = None
    for half_degrees in range(80, 141):
        tilt = math.radians(half_degrees / 2)
        low_ears = min(p.y * math.cos(tilt) - p.z * math.sin(tilt) for p in ears)
        low_brow = min(p.y * math.cos(tilt) - p.z * math.sin(tilt) for p in brow)
        miss = abs(low_brow - low_ears - sunk)
        if best is None or miss < best[0]:
            best = (miss, half_degrees / 2, min(low_ears, low_brow))
    _, degrees, low = best
    put(doc, "print_tilt", f"={degrees:g} deg")
    put(doc, "print_low", f"={low:.2f} mm")
    App.Console.PrintMessage(f"наклон {degrees:g}°\n")


def foam_template(doc):
    """Шаблон поролона: лицевой фланец, раскатанный в плоскость."""
    radius = alias(doc, "face_r")
    for name, source in (("FoamFlatOuter", "FlangeOuterLine"), ("FoamFlatInner", "FlangeInnerLine")):
        doc.getObject(name).Nodes = unrolled(doc.getObject(source), radius)


def export(doc, folder):
    """Сетки всех деталей: низ на столе, середина в нуле."""
    for name, (file, turn) in PRINTS.items():
        shape = doc.getObject(name).Shape
        mesh = MeshPart.meshFromShape(Shape=shape, LinearDeflection=0.05, AngularDeflection=0.25, Relative=False)
        if turn is not None:
            mesh.transform(App.Placement(App.Vector(), turn).toMatrix())
        box = mesh.BoundBox
        mesh.translate(-box.Center.x, -box.Center.y, -box.ZMin)
        if not mesh.isSolid() or mesh.hasSelfIntersections():
            raise RuntimeError(f"{file}: сетка испорчена, размеры не сошлись")
        mesh.write(os.path.join(folder, file))
        box = mesh.BoundBox
        App.Console.PrintMessage(
            f"{file}: {box.XLength:.1f} × {box.YLength:.1f} × {box.ZLength:.1f} мм, {mesh.Volume / 1000:.1f} см³\n"
        )


def main(doc, folder=None):
    doc.recompute()
    stand(doc)
    foam_template(doc)
    doc.recompute()
    export(doc, folder or os.path.dirname(doc.FileName))


if __name__ == "__main__":
    main(App.ActiveDocument)
