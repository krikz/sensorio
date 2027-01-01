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
    foam_template(doc)
    doc.recompute()
    export(doc, folder or os.path.dirname(doc.FileName))


if __name__ == "__main__":
    main(App.ActiveDocument)
