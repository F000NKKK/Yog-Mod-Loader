//! Sending over the network: the host's actions.

use yog_data::with::Raw;
use yog_ids as ids;

actions! {
    /// Sends `payload` on `channel` to `player` (server side).
    SendToPlayer { player: String, channel: String, #[data(with = "Raw")] payload: Vec<u8> } -> bool = ids::service_net::SEND_TO_PLAYER, "actions.YogNetActions.sendToPlayer";
    /// Sends one packet to all players online when the server dispatches it.
    /// True means accepted by the server, not a network delivery acknowledgement.
    /// Off the server thread the host queues the send without blocking the caller.
    BroadcastToPlayers { channel: String, #[data(with = "Raw")] payload: Vec<u8> } -> bool = ids::service_net::BROADCAST_TO_PLAYERS, "YogServerNetwork.broadcastToPlayers";
    /// Sends `payload` on `channel` to the server (client side).
    SendToServer { channel: String, #[data(with = "Raw")] payload: Vec<u8> } -> bool = ids::service_net::SEND_TO_SERVER, "YogClient.sendToServer";
}
