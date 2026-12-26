// Draws all Android sizes of the CavernDS icon: a cave under a grass top, 16 by 16 blocks of flat colour.
//     swift packaging/icons/cavernds/draw.swift      (from the repository's root, on a Mac)
import AppKit

let colours: [Character: Int] = [
    "g": 0x86C95A, "G": 0x5E9E3C,                 // grass
    "d": 0x8C623F, "D": 0x6F4B2F,                 // dirt
    "l": 0x949998, "s": 0x828786, "S": 0x707575,  // stone
    "1": 0x3A4648, "2": 0x223034, "3": 0x0F191C,  // the cave, darker further in
    "t": 0xFFE08A, "o": 0xF2A33A, "w": 0x9A7446,  // torch
]
let cave = [
    "gggggggggggggggg",
    "GgGGgGGGgGGgGGGg",
    "GdGGdGdGGdGGdGdG",
    "ddddDdddddDddddd",
    "sdsssdddssssdsss",
    "ssslssssssssssss",
    "ssssss1111ssslss",
    "ssss11222211ssss",
    "sSs1122222211sss",
    "sss1222222221sss",
    "sss1222tt2221sSs",
    "ss12223oo32221ss",
    "ss12233ww33221ss",
    "ss12333ww33321ss",
    "sl12333ww33321ss",
    "ss123333333321ss",
]
precondition(cave.count == 16 && cave.allSatisfy { $0.count == 16 })

/// The block at a place that may be outside the picture, which Android's icon masks and motion show.
func block(_ x: Int, _ y: Int) -> Character {
    if y < 0 { return "g" }
    let row = Array(cave[min(y, 15)])
    if (0..<16).contains(x) { return row[x] }
    return y < 5 ? row[(x + 16) % 16] : "s"
}

/// `blocks` is how many blocks the picture is across: 16 is the icon to its edges. With
/// `clear`, what is outside the icon is transparent.
func draw(_ path: String, _ size: Int, blocks: Int = 16, clear: Bool = false) {
    let alpha: CGImageAlphaInfo = clear ? .premultipliedLast : .noneSkipLast
    let c = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0,
                      space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: alpha.rawValue)!
    let edge = (blocks - 16) / 2
    // Edges on whole pixels, so every block is sharp.
    func at(_ i: Int) -> Int { Int((Double(i * size) / Double(blocks)).rounded()) }
    for y in 0..<blocks {
        for x in 0..<blocks {
            let (bx, by) = (x - edge, y - edge)
            if clear && !((0..<16).contains(bx) && (0..<16).contains(by)) { continue }
            let v = colours[block(bx, by)]!
            c.setFillColor(CGColor(srgbRed: CGFloat(v >> 16 & 255) / 255, green: CGFloat(v >> 8 & 255) / 255,
                                   blue: CGFloat(v & 255) / 255, alpha: 1))
            c.fill(CGRect(x: at(x), y: size - at(y + 1), width: at(x + 1) - at(x), height: at(y + 1) - at(y)))
        }
    }
    let png = NSBitmapImageRep(cgImage: c.makeImage()!).representation(using: .png, properties: [:])!
    try! png.write(to: URL(fileURLWithPath: path))
}

for (density, scale) in [("mdpi", 1.0), ("hdpi", 1.5), ("xhdpi", 2.0), ("xxhdpi", 3.0), ("xxxhdpi", 4.0)] {
    let folder = "packaging/icons/cavernds/mipmap-\(density)"
    // An adaptive icon shows the middle two thirds.
    draw("\(folder)/ic_launcher_foreground.png", Int(108 * scale), blocks: 24)
    draw("\(folder)/ic_launcher.png", Int(48 * scale))
}
