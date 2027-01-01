use super::*;

#[tokio::test]
async fn node_update_stored_background_command_starting_and_running_are_busy() {
    let database = croffle_engine_core::testing::Database::create().await;
    let device = database.pair().await;
    let (bot, chat) = database.chat(device, "Update test").await;
    let token = Auth::new(database.pool.clone())
        .issue(Kind::Node)
        .await
        .expect("node token");
    let node = Auth::new(database.pool.clone())
        .redeem(&token, Kind::Node, std::net::IpAddr::from([127, 0, 0, 1]))
        .await
        .expect("pair node")
        .id;
    let turn: i64 = sqlx::query_scalar("INSERT INTO croffle.events (actor_id,kind,bot_id,session_id,approval_id,text) VALUES ($1,'ai_started',$2,$3,0,'') RETURNING cursor")
        .bind(device).bind(bot).bind(chat).fetch_one(&database.pool).await.expect("turn");
    sqlx::query("INSERT INTO croffle.background_commands (session_id,bot_id,turn,device_id,node_id,node_job,command) VALUES ($1,$2,$3,$4,$5,md5('update-test'),'test')")
        .bind(chat).bind(bot).bind(turn).bind(device).bind(node).execute(&database.pool).await.expect("starting command");
    assert!(
        stored_busy(&database.pool, node)
            .await
            .expect("starting is busy")
    );
    sqlx::query("UPDATE croffle.background_commands SET state='running' WHERE node_id=$1")
        .bind(node)
        .execute(&database.pool)
        .await
        .expect("running command");
    assert!(
        stored_busy(&database.pool, node)
            .await
            .expect("running is busy")
    );
    sqlx::query("UPDATE croffle.background_commands SET state='succeeded',ended_at=now(),exit_status=0 WHERE node_id=$1")
        .bind(node).execute(&database.pool).await.expect("finish command");
    assert!(
        !stored_busy(&database.pool, node)
            .await
            .expect("finished command")
    );
    database.drop().await;
}
