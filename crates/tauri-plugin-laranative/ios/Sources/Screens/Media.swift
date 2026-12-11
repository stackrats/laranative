import AVKit
import MapKit
import SwiftUI

/// A pin on a map node.
private struct MapPin: Identifiable {
    let id: Int
    let coordinate: CLLocationCoordinate2D
    let title: String?
    let subtitle: String?
    let action: [String: Any]?
}

/// A map with its pins, with MapKit: a pin tapped shows its title, which, tapped, does what the
/// pin says.
struct NodeMap: View {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let node: Node
    @State private var region = MKCoordinateRegion()
    @State private var placed = false
    @State private var chosen: Int?

    private var pins: [MapPin] {
        ((node.json["pins"] as? [Any]) ?? []).enumerated().compactMap { index, value in
            guard let pin = value as? [String: Any],
                let latitude = (pin["latitude"] as? NSNumber)?.doubleValue,
                let longitude = (pin["longitude"] as? NSNumber)?.doubleValue
            else { return nil }
            return MapPin(
                id: index, coordinate: CLLocationCoordinate2D(latitude: latitude, longitude: longitude),
                title: pin["title"] as? String, subtitle: pin["subtitle"] as? String, action: pin["on"] as? [String: Any])
        }
    }

    var body: some View {
        Map(coordinateRegion: $region, annotationItems: pins) { pin in
            MapAnnotation(coordinate: pin.coordinate, anchorPoint: CGPoint(x: 0.5, y: 1)) {
                VStack(spacing: 4) {
                    if chosen == pin.id, let title = pin.title {
                        Button {
                            if let action = pin.action { screens.perform(entry, action) }
                        } label: {
                            VStack(spacing: 1) {
                                Text(title).font(.caption.weight(.semibold))
                                if let subtitle = pin.subtitle {
                                    Text(subtitle).font(.caption2).foregroundStyle(.secondary)
                                }
                            }
                            .padding(.horizontal, 8)
                            .padding(.vertical, 5)
                            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                        }
                        .buttonStyle(.plain)
                    }
                    Image(systemName: "mappin.circle.fill")
                        .font(.title)
                        .symbolRenderingMode(.palette)
                        .foregroundStyle(.white, .red)
                        .onTapGesture { chosen = chosen == pin.id ? nil : pin.id }
                        .accessibilityLabel(pin.title ?? Words.laraNative("laranative_pin"))
                        .accessibilityAddTraits(.isButton)
                }
            }
        }
        .frame(height: node.number("height") ?? 240)
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        .onAppear {
            guard !placed else { return }
            placed = true
            region = shown
        }
    }

    /// Where the map shows: its centre, if it has one; otherwise its pin, or all its pins.
    private var shown: MKCoordinateRegion {
        let zoom = node.number("zoom").map(Double.init) ?? 14
        let defaultDelta = max(360 / pow(2, zoom), 0.005)
        let span = MKCoordinateSpan(latitudeDelta: defaultDelta, longitudeDelta: defaultDelta)
        if let latitude = node.number("latitude"), let longitude = node.number("longitude") {
            return MKCoordinateRegion(
                center: CLLocationCoordinate2D(latitude: Double(latitude), longitude: Double(longitude)), span: span)
        }
        let coordinates = pins.map(\.coordinate)
        guard let first = coordinates.first else {
            return MKCoordinateRegion(center: CLLocationCoordinate2D(latitude: 0, longitude: 0), span: span)
        }
        if coordinates.count == 1 { return MKCoordinateRegion(center: first, span: span) }
        let latitudes = coordinates.map(\.latitude)
        let longitudes = coordinates.map(\.longitude)
        let (south, north) = (latitudes.min() ?? 0, latitudes.max() ?? 0)
        let (west, east) = (longitudes.min() ?? 0, longitudes.max() ?? 0)
        return MKCoordinateRegion(
            center: CLLocationCoordinate2D(latitude: (south + north) / 2, longitude: (west + east) / 2),
            span: MKCoordinateSpan(
                latitudeDelta: max((north - south) * 1.5, 0.005),
                longitudeDelta: max((east - west) * 1.5, 0.005)))
    }
}

/// A video, with AVKit's player: a website's, or a file on the phone.
struct NodeVideo: View {
    let node: Node
    @State private var player: AVPlayer?
    @State private var ended: NSObjectProtocol?

    var body: some View {
        VideoPlayer(player: player)
            .aspectRatio(node.number("aspect") ?? 16 / 9, contentMode: .fit)
            .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
            .onAppear {
                let active: AVPlayer
                if let existing = player {
                    active = existing
                } else {
                    guard let source = node.string("src") else { return }
                    let url = source.hasPrefix("/") ? URL(fileURLWithPath: source) : URL(string: source)
                    guard let url = url else { return }
                    let created = AVPlayer(url: url)
                    created.isMuted = node.bool("muted")
                    player = created
                    active = created
                }
                // Playing again from the start, for one that loops...
                if node.bool("loop"), ended == nil {
                    ended = NotificationCenter.default.addObserver(
                        forName: .AVPlayerItemDidPlayToEndTime, object: active.currentItem, queue: .main
                    ) { _ in
                        active.seek(to: .zero)
                        active.play()
                    }
                }
                if node.bool("autoplay") { active.play() }
            }
            .onDisappear {
                player?.pause()
                if let ended = ended { NotificationCenter.default.removeObserver(ended) }
                ended = nil
            }
    }
}
